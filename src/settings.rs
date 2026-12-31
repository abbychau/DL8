//! Persistent application settings (`HKCU\Software\DL8\Settings`), window placement and the
//! per-user Windows file-association helpers (`.torrent`, `.metalink`, `magnet:` protocol).
//!
//! Associations follow the reversible-backup + `UserChoice` hash approach: the previous class
//! default for each type is stored under `HKCU\Software\DL8\AssocBackup` before being replaced,
//! and a valid `UserChoice` hash makes DL8 the effective handler right away. Removing the
//! association restores the previous value and only ever deletes keys/values that DL8 wrote.

use std::ffi::c_void;
use std::mem::size_of;

use base64::Engine;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, FILETIME, HANDLE, HLOCAL, HWND, SYSTEMTIME, WIN32_ERROR,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW,
    RegQueryInfoKeyW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE,
    KEY_READ, KEY_WRITE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_NONE, REG_OPTION_NON_VOLATILE,
    REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::GetSystemTime;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, SHChangeNotify, ASSOCF_NONE, ASSOCSTR_FRIENDLYAPPNAME, SHCNE_ASSOCCHANGED,
    SHCNF_IDLIST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, GetWindowPlacement, SetWindowPlacement, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWNORMAL,
    WINDOWPLACEMENT,
};

use crate::i18n::{t, tf, Lang};
use crate::util::wide;

pub const SETTINGS_KEY: &str = "Software\\DL8\\Settings";
const ASSOC_BACKUP_KEY: &str = "Software\\DL8\\AssocBackup";
const CAPABILITIES_KEY: &str = "Software\\DL8\\Capabilities";
const FILE_ASSOC_KEY: &str = "Software\\DL8\\Capabilities\\FileAssociations";
const CLASSES_KEY: &str = "Software\\Classes";
const USER_CHOICE_BASE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts";
const APP_DEFAULTS_POLICY_KEY: &str =
    "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\SystemProtectedUserData\\AnyoneRead\\AppDefaults";
const USER_CHOICE_EXPERIENCE: &str =
    "User Choice set via Windows User Experience {D18B6DD5-6124-4341-9318-804003BAFA0B}";

pub const ASSOC_APP_NAME: &str = "DL8";
pub const PROGID_TORRENT: &str = "DL8.Torrent";
pub const PROGID_METALINK: &str = "DL8.Metalink";
pub const PROGID_MAGNET: &str = "DL8.Magnet";

/// The three association targets offered on the Advanced options page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssocKind {
    /// `Software\Classes\.torrent` + UserChoice
    Ext(&'static str),
    /// `Software\Classes\magnet` protocol handler
    Protocol(&'static str),
}

pub struct AssocItem {
    pub id: &'static str,
    /// Localisation key for the list label (e.g. ".torrent 檔案").
    pub label: &'static str,
    pub kind: AssocKind,
    pub progid: &'static str,
}

pub const ASSOC_ITEMS: &[AssocItem] = &[
    AssocItem {
        id: "torrent",
        label: ".torrent 檔案（BT 種子）",
        kind: AssocKind::Ext(".torrent"),
        progid: PROGID_TORRENT,
    },
    AssocItem {
        id: "metalink",
        label: ".metalink 檔案（Metalink 清單）",
        kind: AssocKind::Ext(".metalink"),
        progid: PROGID_METALINK,
    },
    AssocItem {
        id: "magnet",
        label: "magnet: 連結（BT 磁力連結）",
        kind: AssocKind::Protocol("magnet"),
        progid: PROGID_MAGNET,
    },
];

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    // 一般
    pub language: u8,
    pub default_dir: String,
    pub monitor_clipboard: bool,
    pub clipboard_auto_start: bool,
    pub open_folder_on_complete: bool,
    pub notify_on_complete: bool,
    pub minimize_to_tray: bool,
    pub close_to_tray: bool,
    pub show_tray_icon: bool,
    pub confirm_exit_active: bool,
    // 下載
    pub max_concurrent: u32,
    pub max_conn_per_server: u32,
    pub default_split: u32,
    pub min_split_size_mb: u32,
    pub max_overall_limit_kb: u32,
    pub max_retries: u32,
    pub timeout_secs: u32,
    pub resume: bool,
    pub file_allocation: u8,
    pub show_add_dialog: bool,
    // 連線與 BT
    pub proxy_mode: u8,
    pub proxy_host: String,
    pub proxy_port: u16,
    pub proxy_user: String,
    pub proxy_pass: String,
    pub bt_listen_port: u16,
    pub bt_dht: bool,
    pub bt_lpd: bool,
    pub bt_pex: bool,
    pub bt_max_peers: u32,
    pub seed_ratio: f64,
    pub seed_time_min: u32,
    pub seed_after_complete: bool,
    // 介面
    pub show_tree: bool,
    pub show_float: bool,
    pub float_topmost: bool,
    pub remember_window: bool,
    pub dblclick_action: u8,
    pub show_details: bool,
    // 進階
    pub aria2_path: String,
    /// 0 = automatic, otherwise the fixed RPC port (usually 6800).
    pub rpc_port: u16,
    pub session_restore: bool,
    pub extra_args: String,
    // 整合
    pub chrome_integration: bool,
    /// Pause Chrome interception / auto-add when abnormal download bursts are detected.
    pub chrome_burst_guard: bool,
    // 介面狀態（由程式記錄，不在選項對話框編輯）
    pub window_placement: Option<Vec<u8>>,
    pub tree_width: i32,
    pub details_height: i32,
    pub col_widths: Vec<i32>,
    pub sort_col: i32,
    pub sort_asc: bool,
    pub float_x: i32,
    pub float_y: i32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            language: Lang::system_default().index(),
            default_dir: default_download_dir(),
            monitor_clipboard: true,
            clipboard_auto_start: false,
            open_folder_on_complete: false,
            notify_on_complete: true,
            minimize_to_tray: false,
            close_to_tray: false,
            show_tray_icon: true,
            confirm_exit_active: true,
            max_concurrent: 5,
            max_conn_per_server: 4,
            default_split: 4,
            min_split_size_mb: 1,
            max_overall_limit_kb: 0,
            max_retries: 5,
            timeout_secs: 60,
            resume: true,
            file_allocation: 0,
            show_add_dialog: true,
            proxy_mode: 0,
            proxy_host: String::new(),
            proxy_port: 0,
            proxy_user: String::new(),
            proxy_pass: String::new(),
            bt_listen_port: 0,
            bt_dht: true,
            bt_lpd: true,
            bt_pex: true,
            bt_max_peers: 60,
            seed_ratio: 1.0,
            seed_time_min: 0,
            seed_after_complete: true,
            show_tree: true,
            show_float: true,
            float_topmost: true,
            remember_window: true,
            dblclick_action: 0,
            show_details: true,
            aria2_path: String::new(),
            rpc_port: 0,
            session_restore: true,
            extra_args: String::new(),
            chrome_integration: false,
            chrome_burst_guard: true,
            window_placement: None,
            tree_width: 190,
            details_height: 158,
            col_widths: default_col_widths(),
            sort_col: -1,
            sort_asc: true,
            float_x: -1,
            float_y: -1,
        }
    }
}

pub fn default_col_widths() -> Vec<i32> {
    vec![220, 84, 84, 140, 86, 84, 96, 50, 66, 190, 220, 140]
}

pub fn default_download_dir() -> String {
    let profile = std::env::var_os("USERPROFILE")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(r"C:\"));
    profile.join("Downloads").join("DL8").to_string_lossy().into_owned()
}

pub const FILE_ALLOCATION_OPTIONS: [&str; 4] = ["none", "prealloc", "trunc", "falloc"];

impl Settings {
    /// Clamp values into their legal ranges (called after loading and on Apply).
    pub fn sanitize(&mut self) {
        self.language = self.language.min(3);
        if self.default_dir.trim().is_empty() {
            self.default_dir = default_download_dir();
        }
        self.max_concurrent = self.max_concurrent.clamp(1, 16);
        self.max_conn_per_server = self.max_conn_per_server.clamp(1, 16);
        self.default_split = self.default_split.clamp(1, 16);
        self.min_split_size_mb = self.min_split_size_mb.clamp(1, 16);
        self.max_retries = self.max_retries.clamp(1, 100);
        self.timeout_secs = self.timeout_secs.clamp(1, 600);
        self.file_allocation = self.file_allocation.min(3);
        self.proxy_mode = self.proxy_mode.min(2);
        self.bt_max_peers = self.bt_max_peers.clamp(1, 500);
        if !self.seed_ratio.is_finite() || self.seed_ratio < 0.0 {
            self.seed_ratio = 0.0;
        }
        self.seed_ratio = self.seed_ratio.min(100.0);
        self.dblclick_action = self.dblclick_action.min(2);
        if self.col_widths.len() != crate::task::COLUMN_COUNT {
            self.col_widths = default_col_widths();
        }
        for w in self.col_widths.iter_mut() {
            *w = (*w).clamp(24, 2000);
        }
        self.tree_width = self.tree_width.clamp(120, 600);
        self.details_height = self.details_height.clamp(60, 600);
        if self.sort_col >= crate::task::COLUMN_COUNT as i32 {
            self.sort_col = -1;
        }
        if self.rpc_port != 0 && self.rpc_port < 1024 {
            self.rpc_port = 0;
        }
        if self.bt_listen_port != 0 && self.bt_listen_port < 1024 {
            self.bt_listen_port = 0;
        }
    }

    pub fn load() -> Self {
        let mut s = Settings::default();
        let Some(k) = Key::open_cur(SETTINGS_KEY, KEY_READ) else {
            return s;
        };
        s.language = k.get_dword("Language").map(|v| v.min(3) as u8).unwrap_or(s.language);
        if let Some(v) = k.get_sz("DefaultDir") {
            if !v.trim().is_empty() {
                s.default_dir = v;
            }
        }
        s.monitor_clipboard = k.get_bool("MonitorClipboard", s.monitor_clipboard);
        s.clipboard_auto_start = k.get_bool("ClipboardAutoStart", s.clipboard_auto_start);
        s.open_folder_on_complete = k.get_bool("OpenFolderOnComplete", s.open_folder_on_complete);
        s.notify_on_complete = k.get_bool("NotifyOnComplete", s.notify_on_complete);
        s.minimize_to_tray = k.get_bool("MinimizeToTray", s.minimize_to_tray);
        s.close_to_tray = k.get_bool("CloseToTray", s.close_to_tray);
        s.show_tray_icon = k.get_bool("ShowTrayIcon", s.show_tray_icon);
        s.confirm_exit_active = k.get_bool("ConfirmExitActive", s.confirm_exit_active);
        s.max_concurrent = k.get_dword("MaxConcurrent").unwrap_or(s.max_concurrent);
        s.max_conn_per_server = k.get_dword("MaxConnPerServer").unwrap_or(s.max_conn_per_server);
        s.default_split = k.get_dword("DefaultSplit").unwrap_or(s.default_split);
        s.min_split_size_mb = k.get_dword("MinSplitSizeMB").unwrap_or(s.min_split_size_mb);
        s.max_overall_limit_kb = k.get_dword("MaxOverallLimitKB").unwrap_or(s.max_overall_limit_kb);
        s.max_retries = k.get_dword("MaxRetries").unwrap_or(s.max_retries);
        s.timeout_secs = k.get_dword("TimeoutSecs").unwrap_or(s.timeout_secs);
        s.resume = k.get_bool("Resume", s.resume);
        s.file_allocation = k.get_dword("FileAllocation").map(|v| v.min(3) as u8).unwrap_or(s.file_allocation);
        s.show_add_dialog = k.get_bool("ShowAddDialog", s.show_add_dialog);
        s.proxy_mode = k.get_dword("ProxyMode").map(|v| v.min(2) as u8).unwrap_or(s.proxy_mode);
        s.proxy_host = k.get_sz("ProxyHost").unwrap_or_default();
        s.proxy_port = k.get_dword("ProxyPort").unwrap_or(0).min(65535) as u16;
        s.proxy_user = k.get_sz("ProxyUser").unwrap_or_default();
        s.proxy_pass = k.get_sz("ProxyPass").unwrap_or_default();
        s.bt_listen_port = k.get_dword("BtListenPort").unwrap_or(0).min(65535) as u16;
        s.bt_dht = k.get_bool("BtDht", s.bt_dht);
        s.bt_lpd = k.get_bool("BtLpd", s.bt_lpd);
        s.bt_pex = k.get_bool("BtPex", s.bt_pex);
        s.bt_max_peers = k.get_dword("BtMaxPeers").unwrap_or(s.bt_max_peers);
        s.seed_ratio = k
            .get_sz("SeedRatio")
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(s.seed_ratio);
        s.seed_time_min = k.get_dword("SeedTimeMin").unwrap_or(s.seed_time_min);
        s.seed_after_complete = k.get_bool("SeedAfterComplete", s.seed_after_complete);
        s.show_tree = k.get_bool("ShowTree", s.show_tree);
        s.show_float = k.get_bool("ShowFloat", s.show_float);
        s.float_topmost = k.get_bool("FloatTopmost", s.float_topmost);
        s.remember_window = k.get_bool("RememberWindow", s.remember_window);
        s.dblclick_action = k.get_dword("DblclickAction").map(|v| v.min(2) as u8).unwrap_or(s.dblclick_action);
        s.show_details = k.get_bool("ShowDetails", s.show_details);
        s.aria2_path = k.get_sz("Aria2Path").unwrap_or_default();
        s.rpc_port = k.get_dword("RpcPort").unwrap_or(0).min(65535) as u16;
        s.session_restore = k.get_bool("SessionRestore", s.session_restore);
        s.extra_args = k.get_sz("ExtraArgs").unwrap_or_default();
        s.chrome_integration = k.get_bool("ChromeIntegration", s.chrome_integration);
        s.chrome_burst_guard = k.get_bool("ChromeBurstGuard", s.chrome_burst_guard);
        s.window_placement = k.get_binary("WindowPlacement").filter(|b| !b.is_empty());
        s.tree_width = k.get_dword("TreeWidth").map(|v| v as i32).unwrap_or(s.tree_width);
        s.details_height = k.get_dword("DetailsHeight").map(|v| v as i32).unwrap_or(s.details_height);
        s.sort_col = k.get_dword("SortCol").map(|v| v as i32 - 1).unwrap_or(-1);
        s.sort_asc = k.get_bool("SortAsc", true);
        s.float_x = k.get_dword("FloatX").map(|v| v as i32 - 1).unwrap_or(-1);
        s.float_y = k.get_dword("FloatY").map(|v| v as i32 - 1).unwrap_or(-1);
        if let Some(csv) = k.get_sz("ColWidths") {
            let v: Vec<i32> = csv.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() == crate::task::COLUMN_COUNT {
                s.col_widths = v;
            }
        }
        s.sanitize();
        s
    }

    pub fn save(&self) -> bool {
        let Some(k) = Key::create_cur(SETTINGS_KEY) else {
            return false;
        };
        k.set_dword("Language", self.language as u32);
        k.set_sz("DefaultDir", &self.default_dir);
        k.set_dword("MonitorClipboard", self.monitor_clipboard as u32);
        k.set_dword("ClipboardAutoStart", self.clipboard_auto_start as u32);
        k.set_dword("OpenFolderOnComplete", self.open_folder_on_complete as u32);
        k.set_dword("NotifyOnComplete", self.notify_on_complete as u32);
        k.set_dword("MinimizeToTray", self.minimize_to_tray as u32);
        k.set_dword("CloseToTray", self.close_to_tray as u32);
        k.set_dword("ShowTrayIcon", self.show_tray_icon as u32);
        k.set_dword("ConfirmExitActive", self.confirm_exit_active as u32);
        k.set_dword("MaxConcurrent", self.max_concurrent);
        k.set_dword("MaxConnPerServer", self.max_conn_per_server);
        k.set_dword("DefaultSplit", self.default_split);
        k.set_dword("MinSplitSizeMB", self.min_split_size_mb);
        k.set_dword("MaxOverallLimitKB", self.max_overall_limit_kb);
        k.set_dword("MaxRetries", self.max_retries);
        k.set_dword("TimeoutSecs", self.timeout_secs);
        k.set_dword("Resume", self.resume as u32);
        k.set_dword("FileAllocation", self.file_allocation as u32);
        k.set_dword("ShowAddDialog", self.show_add_dialog as u32);
        k.set_dword("ProxyMode", self.proxy_mode as u32);
        k.set_sz("ProxyHost", &self.proxy_host);
        k.set_dword("ProxyPort", self.proxy_port as u32);
        k.set_sz("ProxyUser", &self.proxy_user);
        k.set_sz("ProxyPass", &self.proxy_pass);
        k.set_dword("BtListenPort", self.bt_listen_port as u32);
        k.set_dword("BtDht", self.bt_dht as u32);
        k.set_dword("BtLpd", self.bt_lpd as u32);
        k.set_dword("BtPex", self.bt_pex as u32);
        k.set_dword("BtMaxPeers", self.bt_max_peers);
        k.set_sz("SeedRatio", &format!("{:.2}", self.seed_ratio));
        k.set_dword("SeedTimeMin", self.seed_time_min);
        k.set_dword("SeedAfterComplete", self.seed_after_complete as u32);
        k.set_dword("ShowTree", self.show_tree as u32);
        k.set_dword("ShowFloat", self.show_float as u32);
        k.set_dword("FloatTopmost", self.float_topmost as u32);
        k.set_dword("RememberWindow", self.remember_window as u32);
        k.set_dword("DblclickAction", self.dblclick_action as u32);
        k.set_dword("ShowDetails", self.show_details as u32);
        k.set_sz("Aria2Path", &self.aria2_path);
        k.set_dword("RpcPort", self.rpc_port as u32);
        k.set_dword("SessionRestore", self.session_restore as u32);
        k.set_sz("ExtraArgs", &self.extra_args);
        k.set_dword("ChromeIntegration", self.chrome_integration as u32);
        k.set_dword("ChromeBurstGuard", self.chrome_burst_guard as u32);
        match &self.window_placement {
            Some(b) if !b.is_empty() => {
                k.set_binary("WindowPlacement", b);
            }
            _ => {
                k.delete_value("WindowPlacement");
            }
        }
        k.set_dword("TreeWidth", self.tree_width.max(0) as u32);
        k.set_dword("DetailsHeight", self.details_height.max(0) as u32);
        k.set_dword("SortCol", (self.sort_col + 1).max(0) as u32);
        k.set_dword("SortAsc", self.sort_asc as u32);
        // Store -1 (default/auto) as 0 so an untouched floating window does not come back
        // pinned to the top-left corner after a restart.
        k.set_dword("FloatX", (self.float_x + 1).max(0) as u32);
        k.set_dword("FloatY", (self.float_y + 1).max(0) as u32);
        let csv: Vec<String> = self.col_widths.iter().map(|w| w.to_string()).collect();
        k.set_sz("ColWidths", &csv.join(","));
        true
    }

    /// Delete every value DL8 owns and restore defaults.
    pub fn reset_all() -> bool {
        let w = wide("Software\\DL8\\Settings");
        let ok = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())) == WIN32_ERROR(0) };
        ok || Key::open_cur(SETTINGS_KEY, KEY_READ).is_none()
    }

    /// Global download speed limit in bytes/second (0 = unlimited; `None` = not valid).
    pub fn max_overall_limit_bytes(&self) -> u64 {
        self.max_overall_limit_kb as u64 * 1024
    }

    pub fn proxy_url(&self) -> Option<String> {
        if self.proxy_mode == 0 || self.proxy_host.trim().is_empty() {
            return None;
        }
        let scheme = if self.proxy_mode == 2 { "socks5" } else { "http" };
        let host = self.proxy_host.trim();
        let port = if self.proxy_port == 0 { "" } else { "" };
        let _ = port;
        Some(if self.proxy_port > 0 {
            format!("{scheme}://{host}:{}", self.proxy_port)
        } else {
            format!("{scheme}://{host}")
        })
    }
}

// ---------------------------------------------------------------------------
// Registry helpers
// ---------------------------------------------------------------------------

pub(crate) struct Key(pub(crate) HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

impl Key {
    fn from_result(h: HKEY, rc: WIN32_ERROR) -> Option<Self> {
        if rc == WIN32_ERROR(0) && !h.0.is_null() {
            Some(Key(h))
        } else {
            None
        }
    }

    pub(crate) fn open_cur(path: &str, sam: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<Self> {
        let w = wide(path);
        let mut h = HKEY::default();
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr()), None, sam, &mut h) };
        Self::from_result(h, rc)
    }

    fn open_under(
        parent: HKEY,
        name: &str,
        sam: windows::Win32::System::Registry::REG_SAM_FLAGS,
    ) -> Option<Self> {
        let w = wide(name);
        let mut h = HKEY::default();
        let rc = unsafe { RegOpenKeyExW(parent, PCWSTR(w.as_ptr()), None, sam, &mut h) };
        Self::from_result(h, rc)
    }

    fn create_under(parent: HKEY, name: &str) -> Option<Self> {
        let w = wide(name);
        let mut h = HKEY::default();
        let rc = unsafe {
            RegCreateKeyExW(
                parent,
                PCWSTR(w.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_READ | KEY_WRITE,
                None,
                &mut h,
                None,
            )
        };
        Self::from_result(h, rc)
    }

    pub(crate) fn create_cur(path: &str) -> Option<Self> {
        Self::create_under(HKEY_CURRENT_USER, path)
    }

    pub(crate) fn sub(&self, name: &str) -> Option<Self> {
        Self::create_under(self.0, name)
    }

    fn get_raw(&self, name: &str) -> Option<(REG_VALUE_TYPE, Vec<u8>)> {
        let n = if name.is_empty() {
            None
        } else {
            Some(wide(name))
        };
        let nptr = n.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
        let mut ty = REG_VALUE_TYPE(0);
        let mut cb: u32 = 0;
        let rc =
            unsafe { RegQueryValueExW(self.0, nptr, None, Some(&mut ty), None, Some(&mut cb)) };
        if rc != WIN32_ERROR(0) {
            return None;
        }
        let mut data = vec![0u8; cb.max(1) as usize];
        let mut cb2 = cb;
        let rc = unsafe {
            RegQueryValueExW(
                self.0,
                nptr,
                None,
                Some(&mut ty),
                Some(data.as_mut_ptr()),
                Some(&mut cb2),
            )
        };
        if rc != WIN32_ERROR(0) {
            return None;
        }
        data.truncate(cb2 as usize);
        Some((ty, data))
    }

    fn set_raw(&self, name: &str, ty: REG_VALUE_TYPE, data: Option<&[u8]>) -> bool {
        let n = if name.is_empty() {
            None
        } else {
            Some(wide(name))
        };
        let nptr = n.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
        unsafe { RegSetValueExW(self.0, nptr, None, ty, data) == WIN32_ERROR(0) }
    }

    pub(crate) fn set_sz(&self, name: &str, val: &str) -> bool {
        let w: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = unsafe { std::slice::from_raw_parts(w.as_ptr() as *const u8, w.len() * 2) };
        self.set_raw(name, REG_SZ, Some(bytes))
    }

    fn set_dword(&self, name: &str, v: u32) -> bool {
        self.set_raw(name, REG_DWORD, Some(&v.to_le_bytes()))
    }

    fn set_binary(&self, name: &str, data: &[u8]) -> bool {
        self.set_raw(name, REG_BINARY, Some(data))
    }

    fn set_none(&self, name: &str) -> bool {
        self.set_raw(name, REG_NONE, None)
    }

    pub(crate) fn get_sz(&self, name: &str) -> Option<String> {
        let (ty, data) = self.get_raw(name)?;
        if ty != REG_SZ && ty != REG_EXPAND_SZ {
            return None;
        }
        let units: Vec<u16> = data
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        Some(String::from_utf16_lossy(&units))
    }

    pub(crate) fn get_dword(&self, name: &str) -> Option<u32> {
        let (ty, data) = self.get_raw(name)?;
        if ty != REG_DWORD || data.len() < 4 {
            return None;
        }
        Some(u32::from_le_bytes([data[0], data[1], data[2], data[3]]))
    }

    fn get_bool(&self, name: &str, default: bool) -> bool {
        self.get_dword(name).map(|v| v != 0).unwrap_or(default)
    }

    fn get_binary(&self, name: &str) -> Option<Vec<u8>> {
        let (ty, data) = self.get_raw(name)?;
        if ty != REG_BINARY && ty != REG_NONE {
            return None;
        }
        Some(data)
    }

    pub(crate) fn delete_value(&self, name: &str) -> bool {
        let n = if name.is_empty() {
            None
        } else {
            Some(wide(name))
        };
        let nptr = n.as_ref().map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr()));
        unsafe { RegDeleteValueW(self.0, nptr) == WIN32_ERROR(0) }
    }

    fn last_write_filetime(&self) -> Option<u64> {
        let mut ft = FILETIME::default();
        let rc = unsafe {
            RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Some(&mut ft),
            )
        };
        if rc == WIN32_ERROR(0) {
            Some(((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64)
        } else {
            None
        }
    }

    fn is_empty(&self) -> bool {
        let mut subkeys = 0u32;
        let mut values = 0u32;
        let rc = unsafe {
            RegQueryInfoKeyW(
                self.0,
                None,
                None,
                None,
                Some(&mut subkeys),
                None,
                None,
                Some(&mut values),
                None,
                None,
                None,
                None,
            )
        };
        rc == WIN32_ERROR(0) && subkeys == 0 && values == 0
    }
}

fn delete_cur_key(path: &str) -> bool {
    let w = wide(path);
    unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())) == WIN32_ERROR(0) }
}

pub(crate) fn delete_cur_subtree(path: &str) -> bool {
    let w = wide(path);
    let (tree_rc, key_rc) = unsafe {
        (
            RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())),
            RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(w.as_ptr())),
        )
    };
    tree_rc == WIN32_ERROR(0) || key_rc == WIN32_ERROR(0)
}

// ---------------------------------------------------------------------------
// Window placement
// ---------------------------------------------------------------------------

pub fn capture_window_placement(hwnd: HWND, s: &mut Settings) {
    let mut wp = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if unsafe { GetWindowPlacement(hwnd, &mut wp) }.is_ok() {
        let bytes = unsafe {
            std::slice::from_raw_parts(
                &wp as *const WINDOWPLACEMENT as *const u8,
                size_of::<WINDOWPLACEMENT>(),
            )
        };
        s.window_placement = Some(bytes.to_vec());
    }
}

fn saved_placement(s: &Settings) -> Option<WINDOWPLACEMENT> {
    let bytes = s.window_placement.as_ref()?;
    if bytes.len() != size_of::<WINDOWPLACEMENT>() {
        return None;
    }
    let mut wp = WINDOWPLACEMENT::default();
    unsafe {
        std::ptr::copy_nonoverlapping(
            bytes.as_ptr(),
            &mut wp as *mut WINDOWPLACEMENT as *mut u8,
            bytes.len(),
        );
    }
    wp.length = size_of::<WINDOWPLACEMENT>() as u32;
    Some(wp)
}

/// Apply the saved window placement before the window is shown; returns true when maximized.
pub fn apply_saved_window(hwnd: HWND, s: &Settings) -> bool {
    if !s.remember_window {
        return false;
    }
    let Some(wp) = saved_placement(s) else {
        return false;
    };
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    let rc = wp.rcNormalPosition;
    if rc.right <= vx || rc.left >= vx + vw || rc.bottom <= vy || rc.top >= vy + vh {
        return false;
    }
    let show = if wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 {
        SW_SHOWMAXIMIZED.0 as u32
    } else if wp.showCmd == SW_SHOWMINIMIZED.0 as u32 {
        SW_SHOWNORMAL.0 as u32
    } else {
        wp.showCmd
    };
    let mut wp2 = wp;
    wp2.showCmd = show;
    if unsafe { SetWindowPlacement(hwnd, &wp2) }.is_err() {
        return false;
    }
    show == SW_SHOWMAXIMIZED.0 as u32
}

// ---------------------------------------------------------------------------
// File associations
// ---------------------------------------------------------------------------

fn exe_path() -> String {
    let mut buf = vec![0u16; 1024];
    loop {
        let n = unsafe { GetModuleFileNameW(None, &mut buf) } as usize;
        if n == 0 {
            return String::new();
        }
        if n < buf.len() - 1 || buf.len() >= 32768 {
            buf.truncate(n);
            return String::from_utf16_lossy(&buf);
        }
        let new_len = buf.len() * 2;
        buf.resize(new_len, 0);
    }
}

/// Directory that contains the running `dl8.exe` (used to find `dl8-nmhost.exe` etc.).
pub fn exe_dir() -> std::path::PathBuf {
    std::path::Path::new(&exe_path())
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default()
}

fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, word) in m.iter_mut().enumerate() {
            *word = u32::from_le_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        let (mut a, mut b, mut c, mut d) = (state[0], state[1], state[2], state[3]);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, word) in state.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

fn word_swap(v: u32) -> u32 {
    v.rotate_left(16)
}

/// Scramble function of the Windows `UserChoice` hash (two checksums, base64-encoded).
fn user_choice_hash(input: &str) -> String {
    let units: Vec<u16> = input.encode_utf16().chain(std::iter::once(0)).collect();
    let mut bytes = Vec::with_capacity(units.len() * 2);
    for unit in &units {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    let block_count = bytes.len() / 8;
    if block_count == 0 {
        return String::new();
    }
    let digest = md5(&bytes);
    let md5_0 = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]);
    let md5_1 = u32::from_le_bytes([digest[4], digest[5], digest[6], digest[7]]);
    let c0s: [[u32; 5]; 2] = [
        [md5_0 | 1, 0xCF98B111, 0x87085B9F, 0x12CEB96D, 0x257E1D83],
        [md5_1 | 1, 0xA27416F5, 0xD38396FF, 0x7C932B89, 0xBFA49F69],
    ];
    let c1s: [[u32; 5]; 2] = [
        [md5_0 | 1, 0xEF0569FB, 0x689B6B9F, 0x79F8A395, 0xC3EFEA97],
        [md5_1 | 1, 0xC31713DB, 0xDDCD1F0F, 0x59C3AF2D, 0x35BD1EC9],
    ];
    let mut h0: u32 = 0;
    let mut h1: u32 = 0;
    let mut h0_acc: u32 = 0;
    let mut h1_acc: u32 = 0;
    for i in 0..block_count {
        for j in 0..2 {
            let c0 = &c0s[j];
            let c1 = &c1s[j];
            let off = (i * 2 + j) * 4;
            let mut word = [0u8; 4];
            for (k, b) in word.iter_mut().enumerate() {
                *b = *bytes.get(off + k).unwrap_or(&0);
            }
            let input_word = u32::from_le_bytes(word);

            h0 = h0.wrapping_add(input_word);
            h0 = h0.wrapping_mul(c0[0]);
            h0 = word_swap(h0).wrapping_mul(c0[1]);
            h0 = word_swap(h0).wrapping_mul(c0[2]);
            h0 = word_swap(h0).wrapping_mul(c0[3]);
            h0 = word_swap(h0).wrapping_mul(c0[4]);
            h0_acc = h0_acc.wrapping_add(h0);

            h1 = h1.wrapping_add(input_word);
            h1 = word_swap(h1)
                .wrapping_mul(c1[1])
                .wrapping_add(h1.wrapping_mul(c1[0]));
            h1 = (h1 >> 16)
                .wrapping_mul(c1[2])
                .wrapping_add(h1.wrapping_mul(c1[3]));
            h1 = word_swap(h1).wrapping_mul(c1[4]).wrapping_add(h1);
            h1_acc = h1_acc.wrapping_add(h1);
        }
    }
    let mut out = [0u8; 8];
    out[0..4].copy_from_slice(&(h0 ^ h1).to_le_bytes());
    out[4..8].copy_from_slice(&(h0_acc ^ h1_acc).to_le_bytes());
    base64::engine::general_purpose::STANDARD.encode(out)
}

fn user_choice_input(ext: &str, sid: &str, progid: &str, ft: u64) -> String {
    let hi = (ft >> 32) as u32;
    let lo = (ft & 0xFFFF_FFFF) as u32;
    format!("{ext}{sid}{progid}{hi:08x}{lo:08x}{USER_CHOICE_EXPERIENCE}").to_lowercase()
}

fn system_time_to_filetime(st: &SYSTEMTIME) -> Option<u64> {
    let mut ft = FILETIME::default();
    if unsafe { SystemTimeToFileTime(st, &mut ft) }.is_err() {
        return None;
    }
    Some(((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64)
}

fn now_minute_filetime() -> u64 {
    let mut st = unsafe { GetSystemTime() };
    st.wSecond = 0;
    st.wMilliseconds = 0;
    system_time_to_filetime(&st).unwrap_or(0)
}

fn clamp_minute_filetime(ft: u64) -> u64 {
    let src = FILETIME {
        dwLowDateTime: ft as u32,
        dwHighDateTime: (ft >> 32) as u32,
    };
    let mut st = SYSTEMTIME::default();
    if unsafe { FileTimeToSystemTime(&src, &mut st) }.is_err() {
        return ft;
    }
    st.wSecond = 0;
    st.wMilliseconds = 0;
    system_time_to_filetime(&st).unwrap_or(ft)
}

fn current_user_sid() -> Option<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut len: u32 = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        if len == 0 {
            let _ = CloseHandle(token);
            return None;
        }
        let mut buf = vec![0u8; len as usize];
        let res = GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr() as *mut c_void),
            len,
            &mut len,
        );
        let _ = CloseHandle(token);
        res.ok()?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut raw = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut raw).ok()?;
        let sid = raw.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(raw.0 as *mut c_void)));
        sid.filter(|s| !s.is_empty())
    }
}

fn set_user_choice(ext: &str, progid: &str) -> bool {
    let Some(sid) = current_user_sid() else {
        return false;
    };
    let ext_path = format!("{USER_CHOICE_BASE}\\{ext}");
    if Key::create_cur(&ext_path).is_none() {
        return false;
    }
    let uc_path = format!("{ext_path}\\UserChoice");
    let latest_path = format!("{ext_path}\\UserChoiceLatest");
    for _ in 0..4 {
        let _ = delete_cur_subtree(&uc_path);
        let _ = delete_cur_subtree(&latest_path);
        let ft = now_minute_filetime();
        let hash = user_choice_hash(&user_choice_input(ext, &sid, progid, ft));
        let Some(k) = Key::create_cur(&uc_path) else {
            continue;
        };
        let wrote = k.set_sz("ProgId", progid) && k.set_sz("Hash", &hash);
        let stored = k.get_sz("ProgId").as_deref() == Some(progid)
            && k.get_sz("Hash").as_deref() == Some(hash.as_str());
        let valid = k
            .last_write_filetime()
            .map(|lw| {
                user_choice_hash(&user_choice_input(
                    ext,
                    &sid,
                    progid,
                    clamp_minute_filetime(lw),
                )) == hash
            })
            .unwrap_or(false);
        drop(k);
        if wrote && stored && valid {
            return true;
        }
    }
    false
}

fn user_choice_progid(ext: &str) -> Option<String> {
    let path = format!("{USER_CHOICE_BASE}\\{ext}\\UserChoice");
    let k = Key::open_cur(&path, KEY_READ)?;
    let pid = k.get_sz("ProgId")?;
    if pid.is_empty() {
        return None;
    }
    let stored = k.get_sz("Hash")?;
    let sid = current_user_sid()?;
    let ft = k.last_write_filetime()?;
    let expect = user_choice_hash(&user_choice_input(
        ext,
        &sid,
        &pid,
        clamp_minute_filetime(ft),
    ));
    if stored.eq_ignore_ascii_case(&expect) {
        Some(pid)
    } else {
        None
    }
}

fn user_choice_latest_progid(ext: &str) -> Option<String> {
    let path = format!("{USER_CHOICE_BASE}\\{ext}\\UserChoiceLatest\\ProgId");
    let k = Key::open_cur(&path, KEY_READ)?;
    let pid = k.get_sz("ProgId").or_else(|| k.get_sz(""))?;
    if pid.is_empty() {
        None
    } else {
        Some(pid)
    }
}

fn hash_version_enabled() -> bool {
    let w = wide(APP_DEFAULTS_POLICY_KEY);
    let mut h = HKEY::default();
    let rc = unsafe { RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(w.as_ptr()), None, KEY_READ, &mut h) };
    if rc != WIN32_ERROR(0) {
        return false;
    }
    let k = Key(h);
    k.get_dword("HashVersion").map(|v| v != 0).unwrap_or(false)
}

fn class_default_progid(root: HKEY, ext: &str) -> Option<String> {
    let path = format!("{CLASSES_KEY}\\{ext}");
    let k = Key::open_under(root, &path, KEY_READ)?;
    let pid = k.get_sz("")?;
    if pid.is_empty() {
        None
    } else {
        Some(pid)
    }
}

fn friendly_app_name(ext: &str) -> Option<String> {
    let extw = wide(ext);
    let mut cch: u32 = 0;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            PCWSTR(extw.as_ptr()),
            PCWSTR::null(),
            None,
            &mut cch,
        )
    };
    if hr.is_err() || cch == 0 {
        return None;
    }
    let mut buf = vec![0u16; cch as usize + 1];
    let mut cch2 = buf.len() as u32;
    let hr = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_FRIENDLYAPPNAME,
            PCWSTR(extw.as_ptr()),
            PCWSTR::null(),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut cch2,
        )
    };
    if hr.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn humanize_progid(progid: &str) -> String {
    let p = progid.trim();
    if p.is_empty() {
        return t("其他程式").to_string();
    }
    let p = p.strip_suffix(".exe").or_else(|| p.strip_suffix(".EXE")).unwrap_or(p);
    p.to_string()
}

pub struct AssocStatus {
    pub is_ours: bool,
    pub text: String,
}

fn ext_of(kind: AssocKind) -> &'static str {
    match kind {
        AssocKind::Ext(e) => e,
        AssocKind::Protocol(p) => p,
    }
}

fn backup_key(id: &str) -> String {
    format!("AssocBackup\\{id}")
}

/// Is DL8 currently the effective handler for this association item?
pub fn assoc_status(item: &AssocItem) -> AssocStatus {
    let class_default = class_default_progid(HKEY_CURRENT_USER, ext_of(item.kind))
        .or_else(|| class_default_progid(HKEY_LOCAL_MACHINE, ext_of(item.kind)));
    match item.kind {
        AssocKind::Ext(ext) => {
            let uc = if hash_version_enabled() {
                user_choice_latest_progid(ext)
            } else {
                user_choice_progid(ext)
            };
            let effective = uc.clone().or(class_default);
            let is_ours = effective
                .as_deref()
                .map_or(false, |p| p.eq_ignore_ascii_case(item.progid));
            let blocked = uc
                .as_deref()
                .map_or(false, |p| !p.eq_ignore_ascii_case(item.progid));
            if is_ours {
                AssocStatus {
                    is_ours: true,
                    text: tf("{}（預設）", &[ASSOC_APP_NAME]),
                }
            } else if let Some(pid) = effective {
                let name = friendly_app_name(ext).unwrap_or_else(|| humanize_progid(&pid));
                AssocStatus {
                    is_ours: false,
                    text: if blocked {
                        tf("{}（Windows 使用者選擇）", &[&name])
                    } else {
                        name
                    },
                }
            } else {
                AssocStatus {
                    is_ours: false,
                    text: t("未設定").to_string(),
                }
            }
        }
        AssocKind::Protocol(_) => {
            let is_ours = class_default
                .as_deref()
                .map_or(false, |p| p.eq_ignore_ascii_case(item.progid));
            if is_ours {
                AssocStatus {
                    is_ours: true,
                    text: tf("{}（預設）", &[ASSOC_APP_NAME]),
                }
            } else if let Some(pid) = class_default {
                // A URL protocol's default value is usually its display name ("網際網路資訊服務").
                AssocStatus {
                    is_ours: false,
                    text: humanize_progid(&pid),
                }
            } else {
                AssocStatus {
                    is_ours: false,
                    text: t("未設定").to_string(),
                }
            }
        }
    }
}

fn register_app() {
    let exe = exe_path();
    if exe.is_empty() {
        return;
    }
    let types = t("DL8 下載檔案");
    for (progid, desc, icon) in [
        (PROGID_TORRENT, t(".torrent 檔案"), 0),
        (PROGID_METALINK, t(".metalink 檔案"), 0),
        (PROGID_MAGNET, t("magnet 連結"), 0),
    ] {
        if let Some(k) = Key::create_cur(&format!("{CLASSES_KEY}\\{progid}")) {
            k.set_sz("", desc);
            k.set_sz("FriendlyTypeName", desc);
            if let Some(ic) = k.sub("DefaultIcon") {
                ic.set_sz("", &format!("\"{exe}\",{icon}"));
            }
            if let Some(shell) = k.sub("shell") {
                if progid == PROGID_MAGNET {
                    shell.set_sz("", "open");
                }
                if let Some(open) = shell.sub("open") {
                    if let Some(cmd) = open.sub("command") {
                        cmd.set_sz("", &format!("\"{exe}\" \"%1\""));
                    }
                }
            }
        }
        let _ = types;
    }
    if let Some(cap) = Key::create_cur(CAPABILITIES_KEY) {
        cap.set_sz("ApplicationName", ASSOC_APP_NAME);
        cap.set_sz("ApplicationDescription", t("DL8 原生 Windows 下載管理員（aria2 引擎）"));
        cap.set_sz("ApplicationIcon", &format!("\"{exe}\",0"));
        if let Some(fa) = cap.sub("FileAssociations") {
            fa.set_sz(".torrent", PROGID_TORRENT);
            fa.set_sz(".metalink", PROGID_METALINK);
        }
        if let Some(url) = cap.sub("UrlAssociations") {
            url.set_sz("magnet", PROGID_MAGNET);
        }
    }
    if let Some(ra) = Key::create_cur("Software").and_then(|sw| sw.sub("RegisteredApplications")) {
        ra.set_sz(ASSOC_APP_NAME, CAPABILITIES_KEY);
    }
    let _ = FILE_ASSOC_KEY;
}

/// Apply or remove one association item. Returns true when something was removed (for `on=false`).
fn associate_item(item: &AssocItem, on: bool) -> bool {
    let key_name = ext_of(item.kind);
    let cls_key = format!("{CLASSES_KEY}\\{key_name}");
    let owp_key = format!("{cls_key}\\OpenWithProgids");
    if on {
        register_app();
        let prev = Key::open_cur(&cls_key, KEY_READ)
            .and_then(|k| k.get_sz(""))
            .filter(|v| !v.is_empty());
        if let Some(b) = Key::create_cur(ASSOC_BACKUP_KEY).and_then(|b| b.sub(item.id)) {
            if let Some(p) = prev.as_deref() {
                if !p.eq_ignore_ascii_case(item.progid) {
                    b.set_sz("Default", p);
                }
            }
        }
        if let Some(k) = Key::create_cur(&cls_key) {
            k.set_sz("", item.progid);
        }
        if let Some(k) = Key::create_cur(&owp_key) {
            if matches!(item.kind, AssocKind::Ext(_)) {
                k.set_none(item.progid);
            }
        }
        if matches!(item.kind, AssocKind::Ext(_)) {
            if let Some(k) = Key::create_cur(FILE_ASSOC_KEY) {
                k.set_sz(key_name, item.progid);
            }
            let _ = set_user_choice(key_name, item.progid);
        }
        true
    } else {
        let mut removed = false;
        if matches!(item.kind, AssocKind::Ext(_)) {
            if let Some(k) = Key::open_cur(&owp_key, KEY_READ | KEY_WRITE) {
                if k.delete_value(item.progid) {
                    removed = true;
                }
                if k.is_empty() {
                    drop(k);
                    let _ = delete_cur_key(&owp_key);
                }
            }
            if let Some(k) = Key::open_cur(FILE_ASSOC_KEY, KEY_READ | KEY_WRITE) {
                if k.delete_value(key_name) {
                    removed = true;
                }
            }
        }
        // Clear the class default only when it still points at DL8.
        if let Some(k) = Key::open_cur(&cls_key, KEY_READ | KEY_WRITE) {
            let ours = k
                .get_sz("")
                .as_deref()
                .map_or(false, |v| v.eq_ignore_ascii_case(item.progid));
            if ours && k.delete_value("") {
                removed = true;
            }
            if k.is_empty() {
                drop(k);
                let _ = delete_cur_key(&cls_key);
            }
        }
        // Restore whatever another program had registered before DL8.
        let backup = Key::open_cur(&format!("{ASSOC_BACKUP_KEY}\\{}", item.id), KEY_READ | KEY_WRITE)
            .and_then(|b| {
                let v = b.get_sz("Default");
                let _ = b.delete_value("Default");
                v
            });
        if let Some(prev) = backup {
            if !prev.is_empty() && !prev.eq_ignore_ascii_case(item.progid) {
                if let Some(k) = Key::create_cur(&cls_key) {
                    if k.set_sz("", &prev) {
                        removed = true;
                    }
                }
            }
        }
        let _ = delete_cur_subtree(&format!("{ASSOC_BACKUP_KEY}\\{}", item.id));
        // Drop our ProgID registration key when nothing references it any more.
        let _ = delete_cur_subtree(&format!("{CLASSES_KEY}\\{}", item.progid));
        if matches!(item.kind, AssocKind::Ext(_)) {
            let uc_path = format!("{USER_CHOICE_BASE}\\{key_name}\\UserChoice");
            if let Some(k) = Key::open_cur(&uc_path, KEY_READ) {
                let ours = k
                    .get_sz("ProgId")
                    .as_deref()
                    .map_or(false, |v| v.eq_ignore_ascii_case(item.progid));
                if ours {
                    drop(k);
                    if delete_cur_subtree(&uc_path) {
                        removed = true;
                    }
                }
            }
            let latest_progid_path =
                format!("{USER_CHOICE_BASE}\\{key_name}\\UserChoiceLatest\\ProgId");
            if let Some(k) = Key::open_cur(&latest_progid_path, KEY_READ) {
                let ours = k
                    .get_sz("ProgId")
                    .or_else(|| k.get_sz(""))
                    .as_deref()
                    .map_or(false, |v| v.eq_ignore_ascii_case(item.progid));
                if ours {
                    drop(k);
                    let latest_path = format!("{USER_CHOICE_BASE}\\{key_name}\\UserChoiceLatest");
                    if delete_cur_subtree(&latest_path) {
                        removed = true;
                    }
                }
            }
        }
        removed
    }
}

pub struct AssocApplyReport {
    pub checked: usize,
    pub ours: usize,
    pub removed: usize,
}

/// Apply the checked state of the three association items and notify the shell.
pub fn apply_file_associations(items: &[(&'static str, bool)]) -> AssocApplyReport {
    let mut removed = 0usize;
    for (id, on) in items {
        if let Some(item) = ASSOC_ITEMS.iter().find(|i| i.id == *id) {
            if associate_item(item, *on) && !*on {
                removed += 1;
            }
        }
    }
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
    let mut checked = 0usize;
    let mut ours = 0usize;
    for (id, on) in items {
        if *on {
            checked += 1;
            if let Some(item) = ASSOC_ITEMS.iter().find(|i| i.id == *id) {
                if assoc_status(item).is_ours {
                    ours += 1;
                }
            }
        }
    }
    AssocApplyReport { checked, ours, removed }
    }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_consistent() {
        let mut s = Settings::default();
        assert!(!s.default_dir.is_empty());
        assert_eq!(s.max_concurrent, 5);
        assert!(s.resume);
        assert!(s.session_restore);
        assert_eq!(s.col_widths.len(), crate::task::COLUMN_COUNT);
        s.sanitize();
        assert_eq!(s.max_conn_per_server, 4);
        // Out-of-range values are clamped by sanitize.
        s.max_concurrent = 999;
        s.default_split = 0;
        s.min_split_size_mb = 99;
        s.rpc_port = 80;
        s.seed_ratio = -3.0;
        s.col_widths = vec![1, 2];
        s.sanitize();
        assert_eq!(s.max_concurrent, 16);
        assert_eq!(s.default_split, 1);
        assert_eq!(s.min_split_size_mb, 16);
        assert_eq!(s.rpc_port, 0);
        assert_eq!(s.seed_ratio, 0.0);
        assert_eq!(s.col_widths.len(), crate::task::COLUMN_COUNT);
        assert_eq!(s.proxy_url(), None);
        s.proxy_mode = 2;
        s.proxy_host = "127.0.0.1".into();
        s.proxy_port = 1080;
        assert_eq!(s.proxy_url().as_deref(), Some("socks5://127.0.0.1:1080"));
        s.proxy_mode = 1;
        s.proxy_port = 0;
        assert_eq!(s.proxy_url().as_deref(), Some("http://127.0.0.1"));
        assert_eq!(s.max_overall_limit_bytes(), 0);
        s.max_overall_limit_kb = 512;
        assert_eq!(s.max_overall_limit_bytes(), 512 * 1024);
        assert_eq!(FILE_ALLOCATION_OPTIONS[0], "none");
    }

    #[test]
    fn association_items_are_well_formed() {
        assert_eq!(ASSOC_ITEMS.len(), 3);
        for item in ASSOC_ITEMS {
            assert!(!item.id.is_empty());
            assert!(!item.progid.is_empty());
            assert!(matches!(item.kind, AssocKind::Ext(e) if e.starts_with('.')) || matches!(item.kind, AssocKind::Protocol(p) if p == "magnet"));
        }
    }

    #[test]
    fn user_choice_hash_matches_known_vectors() {
        let sid = "S-1-5-21-4098117661-136943709-826968352-1001";
        let ft = 134427258000000000u64;
        let input = user_choice_input(".tzst", sid, "8Zip.Archive", ft);
        assert_eq!(user_choice_hash(&input), "fA+64S1bFSM=");
        let ft2 = 134426914200000000u64;
        let input2 = user_choice_input(".zipx", sid, "Bandizip.zipx", ft2);
        assert_eq!(user_choice_hash(&input2), "4K1fB7qMODQ=");
        // Our own ProgID goes through the exact same algorithm.
        let ours = user_choice_input(".torrent", sid, PROGID_TORRENT, ft);
        assert!(ours.starts_with(".torrents-1-5-21-"));
        assert!(ours.ends_with(&USER_CHOICE_EXPERIENCE.to_lowercase()));
        assert_eq!(md5(b"").len(), 16);
        assert_eq!(
            md5(b"abc"),
            [0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1, 0x7f, 0x72]
        );
    }

    #[test]
    fn proxy_url_and_limits() {
        let mut s = Settings::default();
        s.max_overall_limit_kb = 256;
        assert_eq!(s.max_overall_limit_bytes(), 262144);
        s.proxy_mode = 1;
        s.proxy_host = "proxy.local".into();
        s.proxy_port = 8080;
        assert_eq!(s.proxy_url().as_deref(), Some("http://proxy.local:8080"));
        s.proxy_mode = 0;
        assert!(s.proxy_url().is_none());
    }
}
