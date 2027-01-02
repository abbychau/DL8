//! Main window: classic three-pane download manager layout (toolbar, category tree, download list, details panel,
//! status bar), system tray icon, floating window, layout/splitters, worker event processing and
//! the window procedure. Command handling lives in `actions.rs`.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, AtomicPtr, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{w, PCSTR, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM, COLORREF, ERROR_ALREADY_EXISTS,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, DrawTextW, Ellipse, GetStockObject, GetSysColor, GetSysColorBrush,
    InvalidateRect, ScreenToClient, SelectObject, SetBkMode, SetTextColor, UpdateWindow, COLOR_BTNFACE,
    COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, DRAW_TEXT_FORMAT, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, HDC, NULL_PEN, TRANSPARENT,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, COPYDATASTRUCT, RemoveClipboardFormatListener};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{
    ImageList_Create, ImageList_Destroy, BTNS_AUTOSIZE, BTNS_BUTTON, BTNS_SEP, CCS_NODIVIDER,
    CDDS_ITEMPREPAINT, CDDS_PREPAINT, CDDS_SUBITEM, CDRF_DODEFAULT, CDRF_NEWFONT,
    CDRF_NOTIFYITEMDRAW, CDRF_NOTIFYSUBITEMDRAW, CDRF_SKIPDEFAULT, DRAWITEMSTRUCT, HDN_ENDTRACKW,
    HIMAGELIST, HTREEITEM, ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES, ICC_PROGRESS_CLASS,
    ICC_STANDARD_CLASSES, ICC_TAB_CLASSES, ICC_TREEVIEW_CLASSES, ICC_UPDOWN_CLASS,
    ICC_WIN95_CLASSES, ILC_COLOR32, INITCOMMONCONTROLSEX, InitCommonControlsEx, LVCF_FMT,
    LVCF_TEXT, LVCF_WIDTH, LVCFMT_LEFT, LVCOLUMNW, LVIF_PARAM,
    LVIF_TEXT, LVIS_SELECTED, LVITEMW, LVN_COLUMNCLICK, LVN_GETINFOTIPW, LVN_ITEMCHANGED,
    LVM_DELETEALLITEMS, LVM_ENSUREVISIBLE, LVM_GETCOLUMNWIDTH, LVM_GETHEADER, LVM_GETITEMCOUNT,
    LVM_GETITEMSTATE, LVM_INSERTCOLUMNW, LVM_INSERTITEMW, LVM_SETCOLUMNW,
    LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETIMAGELIST, LVM_SETITEMSTATE,
    LVM_SETITEMTEXTW, LVSIL_SMALL, LVS_EX_DOUBLEBUFFER, LVS_EX_FULLROWSELECT, LVS_EX_INFOTIP,
    LVS_EX_LABELTIP, LVS_REPORT, LVS_SHOWSELALWAYS, NMHDR, NMLISTVIEW, NMLVCUSTOMDRAW,
    NMLVGETINFOTIPW, NMTREEVIEWW, NM_CUSTOMDRAW, NM_DBLCLK, NM_RCLICK, NMITEMACTIVATE,
    SBARS_SIZEGRIP, SBT_OWNERDRAW, SB_SETPARTS, SB_SETTEXTW, TBBUTTON,
    TBSTATE_ENABLED, TBSTYLE_EX_MIXEDBUTTONS, TBSTYLE_FLAT, TBSTYLE_TOOLTIPS, TBSTYLE_TRANSPARENT,
    TB_ADDBUTTONSW, TB_ADDSTRINGW, TB_AUTOSIZE, TB_BUTTONSTRUCTSIZE, TB_ENABLEBUTTON,
    TB_SETBUTTONSIZE, TB_SETEXTENDEDSTYLE, TB_SETIMAGELIST,
    TREE_VIEW_ITEM_STATE_FLAGS, TVE_EXPAND, TVIF_PARAM, TVIF_STATE, TVIF_TEXT, TVINSERTSTRUCTW,
    TVINSERTSTRUCTW_0, TVITEMW, TVIS_BOLD, TVI_LAST, TVI_ROOT, TVM_DELETEITEM, TVM_EXPAND,
    TVM_INSERTITEMW, TVM_SELECTITEM, TVM_SETITEMW, TVN_SELCHANGEDW, TVS_HASBUTTONS, TVS_HASLINES,
    TVS_INFOTIP, TVS_LINESATROOT, TVS_SHOWSELALWAYS, NM_SETCURSOR,
};
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, ReleaseCapture, SetCapture, SetFocus, VK_DELETE, VK_F5, VK_RETURN,
};
use windows::Win32::UI::Shell::{DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::aria2::{piece_states, PieceState};
use crate::commands::*;
use crate::dialogs;
use crate::i18n::{set_lang, t, tf, Lang};
use crate::settings::{apply_saved_window, capture_window_placement, Settings};
use crate::shell;
use crate::task::{
    apply_snapshot, count_filter, format_eta, format_limit_kb, format_size, format_size_known,
    format_speed, format_unix_time, Category, Filter, Snapshot, Task, TaskStatus, TaskStore,
    ALL_CATEGORIES, COLUMN_COUNT,
};
use crate::ui::details::{self, DetailsData};
use crate::ui::floatwnd;
use crate::ui::icons::{self, ResIcon};
use crate::ui::theme::{self, rgb, s, Fonts};
use crate::ui::tray;
use crate::ui::widgets as wg;
use crate::util::{from_wide_buf, now_unix, tick_ms, wide, wide_no_nul};
use crate::worker::{Command, EventQueue, Worker, WorkerEvent, WorkerSettings};

pub const CLASS_NAME: &str = "Dl8MainWindow";

static APP_PTR: AtomicPtr<AppState> = AtomicPtr::new(std::ptr::null_mut());
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn main_hwnd() -> HWND {
    HWND(MAIN_HWND.load(Ordering::Relaxed) as *mut c_void)
}

pub unsafe fn app_mut() -> &'static mut AppState {
    &mut *APP_PTR.load(Ordering::Relaxed)
}

/// Access the main app state; `None` before initialisation.
pub fn with_app<R>(_hwnd: HWND, f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
    let p = APP_PTR.load(Ordering::Relaxed);
    if p.is_null() {
        return None;
    }
    Some(f(unsafe { &mut *p }))
}

// ---------------------------------------------------------------------------
// Static definitions
// ---------------------------------------------------------------------------

struct ToolDef {
    cmd: u32,
    label: &'static str,
    icon: usize,
    sep_after: bool,
}

const TOOL_DEFS: &[ToolDef] = &[
    ToolDef { cmd: CMD_ADD, label: "新增下載", icon: 0, sep_after: false },
    ToolDef { cmd: CMD_RESUME, label: "開始/繼續", icon: 1, sep_after: false },
    ToolDef { cmd: CMD_PAUSE, label: "暫停", icon: 2, sep_after: false },
    ToolDef { cmd: CMD_RESUME_ALL, label: "全部開始", icon: 3, sep_after: false },
    ToolDef { cmd: CMD_PAUSE_ALL, label: "全部暫停", icon: 4, sep_after: false },
    ToolDef { cmd: CMD_DELETE, label: "刪除", icon: 5, sep_after: true },
    ToolDef { cmd: CMD_OPEN_FOLDER, label: "開啟資料夾", icon: 6, sep_after: false },
    ToolDef { cmd: CMD_OPTIONS, label: "選項", icon: 7, sep_after: false },
];

const TOOL_ICONS: [ResIcon; 8] = [
    ResIcon::Add,
    ResIcon::Start,
    ResIcon::Pause,
    ResIcon::StartAll,
    ResIcon::PauseAll,
    ResIcon::Delete,
    ResIcon::Folder,
    ResIcon::Options,
];

pub const COL_HEADERS: [&str; COLUMN_COUNT] = [
    "檔名", "大小", "已完成", "進度", "速度", "剩餘時間", "狀態", "連線", "分類", "儲存路徑", "網址",
    "完成時間",
];

pub const TREE_STATUS_ROOT: &str = "下載狀態";
pub const TREE_CAT_ROOT: &str = "檔案分類";
pub const TREE_ALL: &str = "全部下載";
pub const TREE_ACTIVE: &str = "正在下載";
pub const TREE_COMPLETE: &str = "已完成";
pub const TREE_PAUSED: &str = "已暫停";
pub const TREE_ERROR: &str = "錯誤";

const TAG_ROOT: isize = 0;
const TAG_ALL: isize = 1;
const TAG_ACTIVE: isize = 2;
const TAG_COMPLETE: isize = 3;
const TAG_PAUSED: isize = 4;
const TAG_ERROR: isize = 5;
const TAG_CATEGORY_BASE: isize = 10;

pub fn tag_to_filter(tag: isize) -> Option<Filter> {
    match tag {
        TAG_ALL => Some(Filter::All),
        TAG_ACTIVE => Some(Filter::Active),
        TAG_COMPLETE => Some(Filter::Complete),
        TAG_PAUSED => Some(Filter::Paused),
        TAG_ERROR => Some(Filter::Error),
        x if x >= TAG_CATEGORY_BASE => {
            Some(Filter::Category(Category::from_code((x - TAG_CATEGORY_BASE) as u8)))
        }
        _ => None,
    }
}

fn filter_to_tag(f: Filter) -> isize {
    match f {
        Filter::All => TAG_ALL,
        Filter::Active => TAG_ACTIVE,
        Filter::Complete => TAG_COMPLETE,
        Filter::Paused => TAG_PAUSED,
        Filter::Error => TAG_ERROR,
        Filter::Category(c) => TAG_CATEGORY_BASE + c.code() as isize,
    }
}

// ---------------------------------------------------------------------------
// AppState
// ---------------------------------------------------------------------------

pub struct AppState {
    pub hwnd: HWND,
    pub hinst: windows::Win32::Foundation::HINSTANCE,
    pub dpi: u32,
    pub fonts: Fonts,
    pub settings: Settings,
    pub menu: HMENU,
    pub haccel: HACCEL,

    pub toolbar: HWND,
    pub toolbar_icons: HIMAGELIST,
    pub tree: HWND,
    pub list: HWND,
    pub details_hwnd: HWND,
    pub statusbar: HWND,
    pub float_hwnd: HWND,
    pub tray_icon: HICON,
    pub tray_added: bool,
    pub list_row_il: HIMAGELIST,
    pub clip_listener: bool,

    pub tb_h: i32,
    pub sb_h: i32,
    pub tree_w: i32,
    pub details_h: i32,
    pub drag_splitter: u8,

    pub store: TaskStore,
    pub pending_adds: HashMap<u64, Task>,
    pub readd_at: HashMap<u64, u64>,
    pub filter: Filter,
    pub sort_col: i32,
    pub sort_asc: bool,
    pub lv_rows: Vec<u64>,
    pub row_cache: Vec<[String; COLUMN_COUNT]>,
    pub selected_ids: Vec<u64>,
    pub rebuilding_list: bool,
    pub details: DetailsData,
    pub tree_handles: Vec<(isize, HTREEITEM)>,
    pub startup_items: Vec<String>,

    pub worker_tx: Option<Sender<Command>>,
    pub worker_queue: Option<Arc<EventQueue>>,
    pub worker_join: Option<std::thread::JoinHandle<()>>,
    pub worker_connected: bool,
    pub worker_version: String,
    pub aria2_version: String,
    pub aria2_error: String,
    pub fatal_shown: bool,
    pub total_speed: u64,
    pub active_count: u32,
    pub completed_count: u32,
    pub unfinished_count: u32,
    pub status_text: String,
    pub aria2_status_text: String,
    pub last_save_ms: u64,

    pub float_hover: bool,
    pub clipboard_seq: u32,
    pub last_clipboard_text: String,
    pub modal_depth: u32,
    pub exiting: bool,
    pub tray_tip: String,
    pub last_title: String,
    pub log_lines: VecDeque<String>,
    /// Persistent UTF-16 buffers for the status bar parts (the status bar keeps the pointers).
    pub status_wide: [Vec<u16>; 5],
    /// External items queued from WM_COPYDATA / WM_DROPFILES and processed via WM_APP_EXTERNAL.
    pub pending_external: Vec<String>,
    /// Items from Chrome integration (native messaging host): added directly and started.
    pub pending_external_auto: Vec<String>,
    /// OLE drop targets (links/text dragged from browsers) for the main and floating windows.
    pub main_drop_target: Option<windows::Win32::System::Ole::IDropTarget>,
    pub float_drop_target: Option<windows::Win32::System::Ole::IDropTarget>,
    /// Recent timestamps of Chrome auto-add requests (burst guard).
    pub chrome_auto_times: VecDeque<Instant>,
}

impl AppState {
    fn new(
        hinst: windows::Win32::Foundation::HINSTANCE,
        settings: Settings,
        store: TaskStore,
        startup_items: Vec<String>,
    ) -> AppState {
        let dpi = 96;
        let mut settings = settings;
        settings.sanitize();
        let tree_w = s(dpi, settings.tree_width);
        let details_h = s(dpi, settings.details_height);
        let sort_col = settings.sort_col;
        let sort_asc = settings.sort_asc;
        AppState {
            hwnd: HWND::default(),
            hinst,
            dpi,
            fonts: Fonts::create(dpi),
            settings,
            menu: build_menu(),
            haccel: HACCEL::default(),
            toolbar: HWND::default(),
            toolbar_icons: HIMAGELIST::default(),
            tree: HWND::default(),
            list: HWND::default(),
            details_hwnd: HWND::default(),
            statusbar: HWND::default(),
            float_hwnd: HWND::default(),
            tray_icon: HICON::default(),
            tray_added: false,
            list_row_il: HIMAGELIST::default(),
            clip_listener: false,
            tb_h: 0,
            sb_h: 0,
            tree_w,
            details_h,
            drag_splitter: 0,
            store,
            pending_adds: HashMap::new(),
            readd_at: HashMap::new(),
            filter: Filter::All,
            sort_col,
            sort_asc,
            lv_rows: Vec::new(),
            row_cache: Vec::new(),
            selected_ids: Vec::new(),
            rebuilding_list: false,
            details: DetailsData::default(),
            tree_handles: Vec::new(),
            startup_items,
            worker_tx: None,
            worker_queue: None,
            worker_join: None,
            worker_connected: false,
            worker_version: String::new(),
            aria2_version: String::new(),
            aria2_error: String::new(),
            fatal_shown: false,
            total_speed: 0,
            active_count: 0,
            completed_count: 0,
            unfinished_count: 0,
            status_text: t("就緒").to_string(),
            aria2_status_text: String::new(),
            last_save_ms: 0,
            float_hover: false,
            clipboard_seq: 0,
            last_clipboard_text: String::new(),
            modal_depth: 0,
            exiting: false,
            tray_tip: String::new(),
            last_title: String::new(),
            log_lines: VecDeque::new(),
            status_wide: [Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            pending_external: Vec::new(),
            pending_external_auto: Vec::new(),
            main_drop_target: None,
            float_drop_target: None,
            chrome_auto_times: VecDeque::new(),
        }
    }

    pub fn task(&self, id: u64) -> Option<&Task> {
        self.store.tasks.iter().find(|t| t.id == id)
    }
    pub fn task_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.store.tasks.iter_mut().find(|t| t.id == id)
    }
    pub fn selected_tasks(&self) -> Vec<Task> {
        self.selected_ids.iter().filter_map(|id| self.task(*id).cloned()).collect()
    }
    pub fn save_store(&mut self) {
        self.store.save();
        self.last_save_ms = tick_ms();
    }
    pub fn send(&self, cmd: Command) -> bool {
        if let Some(tx) = &self.worker_tx {
            tx.send(cmd).is_ok()
        } else {
            false
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

unsafe fn force_light_theme() {
    if let Ok(uxtheme) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(p) = GetProcAddress(uxtheme, PCSTR(135 as *const u8)) {
            let f: extern "system" fn(i32) -> i32 = std::mem::transmute(p);
            let _ = f(3); // SetPreferredAppMode(ForceLight)
        }
        if let Some(p) = GetProcAddress(uxtheme, PCSTR(136 as *const u8)) {
            let f: extern "system" fn() = std::mem::transmute(p);
            f(); // FlushMenuThemes
        }
    }
}

fn work_area() -> RECT {
    let mut work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            Default::default(),
        );
    }
    if work.right <= work.left || work.bottom <= work.top {
        work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    }
    work
}

/// Entry point called from `main()`.
pub fn run() {
    unsafe {
        let ole_ok = windows::Win32::System::Ole::OleInitialize(None).is_ok();
        if !ole_ok {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        }
        force_light_theme();

        // ---- single instance -------------------------------------------------------------
        let args: Vec<String> = std::env::args().skip(1).filter(|a| !a.trim().is_empty()).collect();
        let mutex_name = wide("Local\\DL8_SingleInstance_Mutex");
        let _mutex = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(w!("Dl8MainWindow"), None) {
                if !args.is_empty() {
                    let text = args.join("\n");
                    let units: Vec<u16> = text.encode_utf16().collect();
                    let cds = COPYDATASTRUCT {
                        dwData: 0x3844_4C31,
                        cbData: (units.len() * 2) as u32,
                        lpData: units.as_ptr() as *mut c_void,
                    };
                    let _ = SendMessageW(
                        existing,
                        WM_COPYDATA,
                        Some(WPARAM(0)),
                        Some(LPARAM(&cds as *const COPYDATASTRUCT as isize)),
                    );
                }
                let _ = PostMessageW(Some(existing), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
            }
            if ole_ok {
                windows::Win32::System::Ole::OleUninitialize();
            } else {
                CoUninitialize();
            }
            return;
        }

        let icc = INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES
                | ICC_TREEVIEW_CLASSES
                | ICC_BAR_CLASSES
                | ICC_TAB_CLASSES
                | ICC_STANDARD_CLASSES
                | ICC_WIN95_CLASSES
                | ICC_PROGRESS_CLASS
                | ICC_UPDOWN_CLASS,
        };
        let _ = InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(None)
            .map(|h| windows::Win32::Foundation::HINSTANCE(h.0))
            .unwrap_or_default();
        register_classes(hinst);

        let settings = Settings::load();
        set_lang(Lang::from_u8(settings.language));
        if settings.chrome_integration {
            // Refresh the native messaging host manifest/path in case the app folder moved.
            let _ = crate::chrome::apply_chrome_integration(true);
        }
        let store = TaskStore::load();

        let state = Box::new(AppState::new(hinst, settings, store, args));
        let state_ptr: *mut AppState = Box::into_raw(state);
        APP_PTR.store(state_ptr, Ordering::Relaxed);

        let dpi = GetDpiForSystem().max(96);

        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let ex = WS_EX_APPWINDOW | WS_EX_ACCEPTFILES;
        let mut rc = RECT { left: 0, top: 0, right: s(dpi, 1100), bottom: s(dpi, 700) };
        let _ = AdjustWindowRectEx(&mut rc, style, true, ex);
        let work = work_area();
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let win_w = (rc.right - rc.left).min((ww - s(dpi, 20)).max(s(dpi, 960)));
        let win_h = (rc.bottom - rc.top).min((wh - s(dpi, 20)).max(s(dpi, 620)));
        let x = work.left + ((ww - win_w) / 2).max(0);
        let y = work.top + ((wh - win_h) / 2).max(0);
        let title = wide("DL8");
        let menu = (*state_ptr).menu;
        let hwnd = match CreateWindowExW(
            ex,
            w!("Dl8MainWindow"),
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            win_w,
            win_h,
            None,
            Some(menu),
            Some(hinst),
            Some(state_ptr as *const c_void),
        ) {
            Ok(h) => h,
            Err(_) => {
                drop(Box::from_raw(state_ptr));
                APP_PTR.store(std::ptr::null_mut(), Ordering::Relaxed);
                if ole_ok {
                    windows::Win32::System::Ole::OleUninitialize();
                } else {
                    CoUninitialize();
                }
                return;
            }
        };
        MAIN_HWND.store(hwnd.0 as isize, Ordering::Relaxed);

        let start_maximized = apply_saved_window(hwnd, &(*state_ptr).settings);
        let _ = ShowWindow(hwnd, if start_maximized { SW_SHOWMAXIMIZED } else { SW_SHOWNORMAL });
        let _ = UpdateWindow(hwnd);
        let _ = SetFocus(Some((*state_ptr).list));
        let _ = PostMessageW(Some(hwnd), WM_APP_RUN_STARTUP, WPARAM(0), LPARAM(0));

        let mut msg = MSG::default();
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            let focus = GetFocus();
            let typing = is_text_input(focus);
            let used = if typing {
                0
            } else {
                TranslateAcceleratorW(hwnd, (*state_ptr).haccel, &msg)
            };
            if used == 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let p = APP_PTR.swap(std::ptr::null_mut(), Ordering::Relaxed);
        if !p.is_null() {
            drop(Box::from_raw(p));
        }
        if ole_ok {
            windows::Win32::System::Ole::OleUninitialize();
        } else {
            CoUninitialize();
        }
    }
}

fn is_text_input(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    if n <= 0 {
        return false;
    }
    let cls = String::from_utf16_lossy(&buf[..n as usize]);
    cls.eq_ignore_ascii_case("Edit") || cls.eq_ignore_ascii_case("ComboBox")
}

fn register_classes(hinst: windows::Win32::Foundation::HINSTANCE) {
    let icon = icons::load_icon(hinst, ResIcon::App, 32, 32).unwrap_or_default();
    let name = wide(CLASS_NAME);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(main_wndproc),
        hInstance: hinst,
        hIcon: icon,
        hIconSm: icon,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: unsafe { GetSysColorBrush(COLOR_BTNFACE) },
        lpszClassName: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }
    details::register(hinst);
    floatwnd::register(hinst);
    dialogs::register_classes(hinst);
    dialogs::register_options_class(hinst);
}

// ---------------------------------------------------------------------------
// Menus & accelerators
// ---------------------------------------------------------------------------

unsafe fn menu_add(menu: HMENU, id: u32, label: &str) {
    let w = wide(label);
    let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
}
unsafe fn menu_sep(menu: HMENU) {
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
}
unsafe fn menu_sub(menu: HMENU, label: &str, sub: HMENU) {
    let w = wide(label);
    let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(w.as_ptr()));
}

fn build_limit_submenu() -> HMENU {
    unsafe {
        let m = CreatePopupMenu().unwrap_or_default();
        menu_add(m, CMD_LIMIT_NONE, t("不限"));
        menu_sep(m);
        menu_add(m, CMD_LIMIT_128, "128 KB/s");
        menu_add(m, CMD_LIMIT_256, "256 KB/s");
        menu_add(m, CMD_LIMIT_512, "512 KB/s");
        menu_add(m, CMD_LIMIT_1024, "1 MB/s");
        menu_sep(m);
        menu_add(m, CMD_LIMIT_CUSTOM, t("自訂…"));
        m
    }
}

fn build_menu() -> HMENU {
    unsafe {
        let root = CreateMenu().unwrap_or_default();

        let file = CreatePopupMenu().unwrap_or_default();
        menu_add(file, CMD_ADD, t("新增下載…\tCtrl+N"));
        menu_add(file, CMD_ADD_CLIPBOARD, t("從剪貼簿新增\tCtrl+V"));
        menu_add(file, CMD_IMPORT_URLS, t("匯入 URL 清單文字檔…"));
        menu_sep(file);
        menu_add(file, CMD_EXIT, t("結束(&X)"));
        menu_sub(root, t("檔案(&F)"), file);

        let edit = CreatePopupMenu().unwrap_or_default();
        menu_add(edit, CMD_SELECT_ALL, t("全選\tCtrl+A"));
        menu_add(edit, CMD_COPY_URL, t("複製網址\tCtrl+C"));
        menu_add(edit, CMD_COPY_PATH, t("複製檔案路徑"));
        menu_add(edit, CMD_PASTE_ADD, t("貼上並新增"));
        menu_sub(root, t("編輯(&E)"), edit);

        let view = CreatePopupMenu().unwrap_or_default();
        menu_add(view, CMD_TOGGLE_TREE, t("分類樹"));
        menu_add(view, CMD_TOGGLE_DETAILS, t("詳細資訊面板"));
        menu_add(view, CMD_TOGGLE_FLOAT, t("懸浮窗"));
        menu_add(view, CMD_TOGGLE_TRAY, t("系統匣圖示"));
        menu_sep(view);
        menu_add(view, CMD_REFRESH, t("重新整理\tF5"));
        menu_sub(root, t("檢視(&V)"), view);

        let dl = CreatePopupMenu().unwrap_or_default();
        menu_add(dl, CMD_RESUME, t("開始／繼續"));
        menu_add(dl, CMD_PAUSE, t("暫停"));
        menu_add(dl, CMD_RESUME_ALL, t("全部開始"));
        menu_add(dl, CMD_PAUSE_ALL, t("全部暫停"));
        menu_sep(dl);
        menu_add(dl, CMD_DELETE, t("刪除…\tDel"));
        menu_add(dl, CMD_REMOVE, t("從清單移除"));
        menu_add(dl, CMD_REDOWNLOAD, t("重新下載"));
        menu_sep(dl);
        menu_add(dl, CMD_OPEN_FILE, t("開啟檔案"));
        menu_add(dl, CMD_OPEN_FOLDER, t("開啟資料夾"));
        menu_sep(dl);
        menu_add(dl, CMD_PROPERTIES, t("內容"));
        menu_sub(root, t("下載(&D)"), dl);

        let tools = CreatePopupMenu().unwrap_or_default();
        menu_add(tools, CMD_OPTIONS, t("選項…"));
        let limit = build_limit_submenu();
        menu_sub(tools, t("速度限制"), limit);
        menu_sep(tools);
        menu_add(tools, CMD_ARIA2_LOG, t("aria2 日誌"));
        menu_sub(root, t("工具(&T)"), tools);

        let help = CreatePopupMenu().unwrap_or_default();
        menu_add(help, CMD_ABOUT, t("關於 DL8(&A)"));
        menu_sub(root, t("說明(&H)"), help);

        root
    }
}

fn build_accel() -> Option<HACCEL> {
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateAcceleratorTableW, ACCEL, ACCEL_VIRT_FLAGS, FCONTROL, FVIRTKEY,
    };
    let a = |mods: &[ACCEL_VIRT_FLAGS], key: u16, cmd: u32| ACCEL {
        fVirt: ACCEL_VIRT_FLAGS(mods.iter().fold(0u8, |acc, m| acc | m.0)),
        key,
        cmd: cmd as u16,
    };
    let ctrl = [FVIRTKEY, FCONTROL];
    let plain = [FVIRTKEY];
    let accels = [
        a(&ctrl, b'N' as u16, CMD_ADD),
        a(&ctrl, b'V' as u16, CMD_ADD_CLIPBOARD),
        a(&ctrl, b'A' as u16, CMD_SELECT_ALL),
        a(&ctrl, b'C' as u16, CMD_COPY_URL),
        a(&plain, VK_F5.0, CMD_REFRESH),
        a(&plain, VK_DELETE.0, CMD_DELETE),
        a(&plain, VK_RETURN.0, CMD_PROPERTIES),
        // Alt+F4 is intentionally left to the system so it arrives as WM_SYSCOMMAND(SC_CLOSE)
        // -> WM_CLOSE and therefore honours "close to tray" (File -> Exit still exits for real).
    ];
    unsafe { CreateAcceleratorTableW(&accels).ok() }
}

fn makelong(lo: i32, hi: i32) -> isize {
    ((((hi as u32) & 0xFFFF) << 16) | ((lo as u32) & 0xFFFF)) as i32 as isize
}

// ---------------------------------------------------------------------------
// Toolbar
// ---------------------------------------------------------------------------

fn create_toolbar(app: &mut AppState) {
    let dpi = app.dpi;
    icons::destroy_imagelist(app.toolbar_icons);
    app.toolbar_icons = icons::build_imagelist(app.hinst, s(dpi, 24), &TOOL_ICONS).unwrap_or_default();
    let tb_style = wg::WS_CHILD
        | wg::WS_VISIBLE
        | wg::WS_CLIPSIBLINGS
        | TBSTYLE_FLAT
        | TBSTYLE_TOOLTIPS
        | TBSTYLE_TRANSPARENT
        | (CCS_NODIVIDER as u32);
    let tb = wg::create_window(0, w!("ToolbarWindow32"), "", tb_style, 0, 0, 10, 10, Some(app.hwnd), ID_TOOLBAR as usize, None)
        .unwrap_or_default();
    app.toolbar = tb;
    if tb.0.is_null() {
        return;
    }
    unsafe {
        SendMessageW(tb, TB_BUTTONSTRUCTSIZE, Some(WPARAM(size_of::<TBBUTTON>())), None);
        SendMessageW(tb, TB_SETEXTENDEDSTYLE, None, Some(LPARAM(TBSTYLE_EX_MIXEDBUTTONS as isize)));
        SendMessageW(tb, TB_SETIMAGELIST, None, Some(LPARAM(app.toolbar_icons.0 as isize)));
        SendMessageW(tb, WM_SETFONT, Some(WPARAM(app.fonts.ui.0 as usize)), Some(LPARAM(1)));
        let mut strings: Vec<u16> = Vec::new();
        for def in TOOL_DEFS {
            strings.extend(t(def.label).encode_utf16());
            strings.push(0);
        }
        strings.push(0);
        let first = SendMessageW(tb, TB_ADDSTRINGW, None, Some(LPARAM(strings.as_ptr() as isize))).0 as isize;
        let mut buttons: Vec<TBBUTTON> = Vec::new();
        let mut str_idx = first;
        for def in TOOL_DEFS {
            buttons.push(TBBUTTON {
                iBitmap: def.icon as i32,
                idCommand: def.cmd as i32,
                fsState: TBSTATE_ENABLED as u8,
                fsStyle: (BTNS_BUTTON | BTNS_AUTOSIZE) as u8,
                dwData: def.cmd as usize,
                iString: str_idx,
                ..Default::default()
            });
            str_idx += 1;
            if def.sep_after {
                buttons.push(TBBUTTON {
                    iBitmap: s(dpi, 8),
                    fsStyle: BTNS_SEP as u8,
                    ..Default::default()
                });
            }
        }
        SendMessageW(tb, TB_SETBUTTONSIZE, None, Some(LPARAM(makelong(s(dpi, 78), s(dpi, 54)))));
        SendMessageW(tb, TB_ADDBUTTONSW, Some(WPARAM(buttons.len())), Some(LPARAM(buttons.as_ptr() as isize)));
        SendMessageW(tb, TB_AUTOSIZE, None, None);
    }
}

pub fn update_toolbar_states(app: &mut AppState) {
    if app.toolbar.0.is_null() {
        return;
    }
    let sel = app.selected_tasks();
    let has_sel = !sel.is_empty();
    let can_resume = sel
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Paused | TaskStatus::Error));
    let can_pause = sel
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Active | TaskStatus::Waiting) && !t.gid.is_empty());
    let can_open_folder = has_sel;
    let any_paused = app.store.tasks.iter().any(|t| t.status == TaskStatus::Paused);
    let any_running = app
        .store
        .tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Active | TaskStatus::Waiting));
    let set = |cmd: u32, on: bool| unsafe {
        SendMessageW(
            app.toolbar,
            TB_ENABLEBUTTON,
            Some(WPARAM(cmd as usize)),
            Some(LPARAM(makelong(if on { 1 } else { 0 }, 0))),
        );
    };
    set(CMD_ADD, true);
    set(CMD_RESUME, can_resume);
    set(CMD_PAUSE, can_pause);
    set(CMD_RESUME_ALL, any_paused);
    set(CMD_PAUSE_ALL, any_running);
    set(CMD_DELETE, has_sel);
    set(CMD_OPEN_FOLDER, can_open_folder);
    set(CMD_OPTIONS, true);
}

/// Enable/disable menu items and sync check marks.
pub fn update_menu_state(app: &mut AppState) {
    if app.menu.0.is_null() {
        return;
    }
    let sel = app.selected_tasks();
    let has_sel = !sel.is_empty();
    let can_resume = sel
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Paused | TaskStatus::Error));
    let can_pause = sel
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Active | TaskStatus::Waiting) && !t.gid.is_empty());
    let can_open_file = sel.iter().any(|t| t.status == TaskStatus::Complete);
    let any_paused = app.store.tasks.iter().any(|t| t.status == TaskStatus::Paused);
    let any_running = app
        .store
        .tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Active | TaskStatus::Waiting));
    unsafe {
        let enable = |cmd: u32, on: bool| {
            let _ = EnableMenuItem(app.menu, cmd, MF_BYCOMMAND | if on { MF_ENABLED } else { MF_GRAYED });
        };
        enable(CMD_RESUME, can_resume);
        enable(CMD_PAUSE, can_pause);
        enable(CMD_RESUME_ALL, any_paused);
        enable(CMD_PAUSE_ALL, any_running);
        enable(CMD_DELETE, has_sel);
        enable(CMD_REMOVE, has_sel);
        enable(CMD_REDOWNLOAD, has_sel);
        enable(CMD_OPEN_FILE, can_open_file);
        enable(CMD_OPEN_FOLDER, has_sel);
        enable(CMD_PROPERTIES, has_sel);
        enable(CMD_COPY_URL, has_sel);
        enable(CMD_COPY_PATH, has_sel);
        let check = |cmd: u32, on: bool| {
            let _ = CheckMenuItem(
                app.menu,
                cmd,
                MF_BYCOMMAND.0 | if on { MF_CHECKED.0 } else { MF_UNCHECKED.0 },
            );
        };
        check(CMD_TOGGLE_TREE, app.settings.show_tree);
        check(CMD_TOGGLE_DETAILS, app.settings.show_details);
        check(CMD_TOGGLE_FLOAT, app.settings.show_float);
        check(CMD_TOGGLE_TRAY, app.settings.show_tray_icon);
        let checked_cmd = limit_kb_to_cmd(app.settings.max_overall_limit_kb);
        let _ = CheckMenuRadioItem(
            app.menu,
            CMD_LIMIT_NONE,
            CMD_LIMIT_CUSTOM,
            checked_cmd,
            MF_BYCOMMAND.0,
        );
    }
}

// ---------------------------------------------------------------------------
// Tree view
// ---------------------------------------------------------------------------

fn create_tree(app: &mut AppState) {
    let style = wg::WS_CHILD
        | wg::WS_VISIBLE
        | wg::WS_TABSTOP
        | TVS_HASLINES
        | TVS_HASBUTTONS
        | TVS_LINESATROOT
        | TVS_SHOWSELALWAYS
        | TVS_INFOTIP;
    let h = wg::create_window(wg::WS_EX_CLIENTEDGE, w!("SysTreeView32"), "", style, 0, 0, 10, 10, Some(app.hwnd), ID_TREE as usize, None)
        .unwrap_or_default();
    wg::set_font(h, app.fonts.ui);
    app.tree = h;
}

fn tree_insert(app: &mut AppState, parent: HTREEITEM, text: &str, tag: isize, bold: bool) -> HTREEITEM {
    let wtext = wide(text);
    let mut item = TVITEMW {
        mask: TVIF_TEXT | TVIF_PARAM | TVIF_STATE,
        pszText: PWSTR(wtext.as_ptr() as *mut u16),
        cchTextMax: wtext.len() as i32,
        lParam: LPARAM(tag),
        ..Default::default()
    };
    if bold {
        item.state = TREE_VIEW_ITEM_STATE_FLAGS(TVIS_BOLD.0);
        item.stateMask = TVIS_BOLD;
    }
    let ins = TVINSERTSTRUCTW {
        hParent: parent,
        hInsertAfter: TVI_LAST,
        Anonymous: TVINSERTSTRUCTW_0 { item },
    };
    let h = unsafe {
        SendMessageW(
            app.tree,
            TVM_INSERTITEMW,
            Some(WPARAM(0)),
            Some(LPARAM(&ins as *const TVINSERTSTRUCTW as isize)),
        )
    };
    let hitem = HTREEITEM(h.0);
    app.tree_handles.push((tag, hitem));
    hitem
}

fn tree_label(tag: isize, tasks: &[Task]) -> String {
    let count = tag_to_filter(tag).map(|f| count_filter(tasks, f)).unwrap_or(0);
    let name: &'static str = match tag {
        TAG_ALL => TREE_ALL,
        TAG_ACTIVE => TREE_ACTIVE,
        TAG_COMPLETE => TREE_COMPLETE,
        TAG_PAUSED => TREE_PAUSED,
        TAG_ERROR => TREE_ERROR,
        x if x >= TAG_CATEGORY_BASE => Category::from_code((x - TAG_CATEGORY_BASE) as u8).key(),
        _ => return String::new(),
    };
    format!("{} ({})", t(name), count)
}

pub fn update_tree_counts(app: &mut AppState) {
    if app.tree.0.is_null() {
        return;
    }
    let handles = app.tree_handles.clone();
    for (tag, hitem) in handles {
        if tag == TAG_ROOT || hitem.0 == 0 {
            continue;
        }
        let text = tree_label(tag, &app.store.tasks);
        let wtext = wide(&text);
        let item = TVITEMW {
            mask: TVIF_TEXT,
            hItem: hitem,
            pszText: PWSTR(wtext.as_ptr() as *mut u16),
            cchTextMax: wtext.len() as i32,
            ..Default::default()
        };
        unsafe {
            SendMessageW(
                app.tree,
                TVM_SETITEMW,
                Some(WPARAM(0)),
                Some(LPARAM(&item as *const TVITEMW as isize)),
            );
        }
    }
}

pub fn rebuild_tree(app: &mut AppState) {
    if app.tree.0.is_null() {
        return;
    }
    unsafe {
        SendMessageW(app.tree, TVM_DELETEITEM, Some(WPARAM(0)), Some(LPARAM(TVI_ROOT.0 as isize)));
    }
    app.tree_handles.clear();
    let root1 = tree_insert(app, TVI_ROOT, t(TREE_STATUS_ROOT), TAG_ROOT, true);
    for (tag, key) in [
        (TAG_ALL, TREE_ALL),
        (TAG_ACTIVE, TREE_ACTIVE),
        (TAG_COMPLETE, TREE_COMPLETE),
        (TAG_PAUSED, TREE_PAUSED),
        (TAG_ERROR, TREE_ERROR),
    ] {
        tree_insert(app, root1, t(key), tag, false);
    }
    let root2 = tree_insert(app, TVI_ROOT, t(TREE_CAT_ROOT), TAG_ROOT, true);
    for c in ALL_CATEGORIES {
        tree_insert(app, root2, &c.label(), TAG_CATEGORY_BASE + c.code() as isize, false);
    }
    unsafe {
        SendMessageW(app.tree, TVM_EXPAND, Some(WPARAM(TVE_EXPAND.0 as usize)), Some(LPARAM(root1.0 as isize)));
        SendMessageW(app.tree, TVM_EXPAND, Some(WPARAM(TVE_EXPAND.0 as usize)), Some(LPARAM(root2.0 as isize)));
    }
    update_tree_counts(app);
    let want_tag = filter_to_tag(app.filter);
    let hitem = app
        .tree_handles
        .iter()
        .find(|(tag, _)| *tag == want_tag)
        .map(|(_, h)| *h)
        .unwrap_or_default();
    if hitem.0 != 0 {
        unsafe {
            // TVGN_CARET = 9
            SendMessageW(app.tree, TVM_SELECTITEM, Some(WPARAM(9)), Some(LPARAM(hitem.0 as isize)));
        }
    }
}

// ---------------------------------------------------------------------------
// List view
// ---------------------------------------------------------------------------

fn create_list(app: &mut AppState) {
    let dpi = app.dpi;
    let style = wg::WS_CHILD | wg::WS_VISIBLE | wg::WS_TABSTOP | LVS_REPORT | LVS_SHOWSELALWAYS;
    let h = wg::create_window(wg::WS_EX_CLIENTEDGE, w!("SysListView32"), "", style, 0, 0, 10, 10, Some(app.hwnd), ID_LIST as usize, None)
        .unwrap_or_default();
    wg::set_font(h, app.fonts.ui);
    app.list = h;
    if h.0.is_null() {
        return;
    }
    unsafe {
        SendMessageW(
            h,
            LVM_SETEXTENDEDLISTVIEWSTYLE,
            Some(WPARAM(0)),
            Some(LPARAM((LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_INFOTIP | LVS_EX_LABELTIP) as isize)),
        );
    }
    let row_h = s(dpi, 27);
    let il = unsafe { ImageList_Create(1, row_h, ILC_COLOR32, 1, 1) };
    if il.0 != 0 {
        app.list_row_il = il;
        unsafe {
            SendMessageW(h, LVM_SETIMAGELIST, Some(WPARAM(LVSIL_SMALL as usize)), Some(LPARAM(il.0 as isize)));
        }
    }
    for (i, title) in COL_HEADERS.iter().enumerate() {
        let wtext = wide(t(title));
        let width = s(dpi, app.settings.col_widths.get(i).copied().unwrap_or(100));
        let col = LVCOLUMNW {
            mask: LVCF_FMT | LVCF_WIDTH | LVCF_TEXT,
            fmt: LVCFMT_LEFT,
            cx: width,
            pszText: PWSTR(wtext.as_ptr() as *mut u16),
            cchTextMax: wtext.len() as i32,
            iSubItem: i as i32,
            ..Default::default()
        };
        unsafe {
            SendMessageW(h, LVM_INSERTCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&col as *const LVCOLUMNW as isize)));
        }
    }
}

pub fn update_list_headers(app: &mut AppState) {
    if app.list.0.is_null() {
        return;
    }
    for (i, title) in COL_HEADERS.iter().enumerate() {
        let wtext = wide(t(title));
        let col = LVCOLUMNW {
            mask: LVCF_TEXT,
            pszText: PWSTR(wtext.as_ptr() as *mut u16),
            cchTextMax: wtext.len() as i32,
            iSubItem: i as i32,
            ..Default::default()
        };
        unsafe {
            SendMessageW(app.list, LVM_SETCOLUMNW, Some(WPARAM(i)), Some(LPARAM(&col as *const LVCOLUMNW as isize)));
        }
    }
}

pub fn save_col_widths(app: &mut AppState) {
    if app.list.0.is_null() {
        return;
    }
    let dpi = app.dpi.max(1) as f64;
    for i in 0..COLUMN_COUNT {
        let w = unsafe { SendMessageW(app.list, LVM_GETCOLUMNWIDTH, Some(WPARAM(i)), Some(LPARAM(0))) }.0 as i32;
        if w > 0 && i < app.settings.col_widths.len() {
            app.settings.col_widths[i] = ((w as f64) * 96.0 / dpi).round().max(24.0) as i32;
        }
    }
}

/// Called from the Options dialog "重設欄寬" button.
pub fn apply_column_widths_from_dialog(_owner: HWND, widths: &[i32]) {
    let p = APP_PTR.load(Ordering::Relaxed);
    if p.is_null() {
        return;
    }
    let app = unsafe { &mut *p };
    if app.list.0.is_null() {
        return;
    }
    for (i, w) in widths.iter().enumerate().take(COLUMN_COUNT) {
        unsafe {
            SendMessageW(app.list, LVM_SETCOLUMNWIDTH, Some(WPARAM(i)), Some(LPARAM(s(app.dpi, *w) as isize)));
        }
        if i < app.settings.col_widths.len() {
            app.settings.col_widths[i] = *w;
        }
    }
    app.settings.save();
}

fn lv_insert_row(list: HWND, row: usize, id: u64, cells: &[String; COLUMN_COUNT]) {
    let w0 = wide(&cells[0]);
    let item = LVITEMW {
        mask: LVIF_TEXT | LVIF_PARAM,
        iItem: row as i32,
        iSubItem: 0,
        pszText: PWSTR(w0.as_ptr() as *mut u16),
        cchTextMax: w0.len() as i32,
        lParam: LPARAM(id as isize),
        ..Default::default()
    };
    unsafe {
        SendMessageW(list, LVM_INSERTITEMW, Some(WPARAM(0)), Some(LPARAM(&item as *const LVITEMW as isize)));
    }
    for col in 1..COLUMN_COUNT {
        lv_set_cell(list, row, col, &cells[col]);
    }
}

fn lv_set_cell(list: HWND, row: usize, col: usize, text: &str) {
    let w = wide(text);
    let mut item = LVITEMW {
        mask: LVIF_TEXT,
        iItem: row as i32,
        iSubItem: col as i32,
        pszText: PWSTR(w.as_ptr() as *mut u16),
        cchTextMax: w.len() as i32,
        ..Default::default()
    };
    unsafe {
        SendMessageW(list, LVM_SETITEMTEXTW, Some(WPARAM(row)), Some(LPARAM(&mut item as *mut LVITEMW as isize)));
    }
}

pub fn task_cells(task: &Task) -> [String; COLUMN_COUNT] {
    [
        task.name.clone(),
        format_size_known(task.total_length),
        format_size_known(task.completed_length),
        format!("{:.1}%", task.progress() * 100.0),
        if task.status == TaskStatus::Active {
            format_speed(task.speed)
        } else {
            "—".to_string()
        },
        format_eta(task.eta()),
        task.status_text(),
        if task.connections > 0 {
            task.connections.to_string()
        } else {
            "—".to_string()
        },
        task.category().label(),
        task.effective_path(),
        task.urls.first().cloned().unwrap_or_default(),
        format_unix_time(task.completed_at),
    ]
}

pub fn sync_selection_from_list(app: &mut AppState) {
    if app.list.0.is_null() {
        return;
    }
    let mut ids: Vec<u64> = Vec::new();
    let count = unsafe { SendMessageW(app.list, LVM_GETITEMCOUNT, None, None) }.0 as usize;
    for row in 0..count {
        let st = unsafe { SendMessageW(app.list, LVM_GETITEMSTATE, Some(WPARAM(row)), Some(LPARAM(LVIS_SELECTED.0 as isize))) }.0 as u32;
        if st & LVIS_SELECTED.0 != 0 {
            if let Some(id) = app.lv_rows.get(row) {
                ids.push(*id);
            }
        }
    }
    ids.sort_unstable();
    app.selected_ids = ids;
}

pub fn select_only_row(app: &mut AppState, row: usize) {
    if app.list.0.is_null() {
        return;
    }
    app.rebuilding_list = true;
    let count = unsafe { SendMessageW(app.list, LVM_GETITEMCOUNT, None, None) }.0 as usize;
    for r in 0..count {
        let mut item = LVITEMW {
            stateMask: LVIS_SELECTED,
            state: if r == row { LVIS_SELECTED } else { windows::Win32::UI::Controls::LIST_VIEW_ITEM_STATE_FLAGS(0) },
            ..Default::default()
        };
        unsafe {
            SendMessageW(app.list, LVM_SETITEMSTATE, Some(WPARAM(r)), Some(LPARAM(&mut item as *mut LVITEMW as isize)));
        }
    }
    app.rebuilding_list = false;
    sync_selection_from_list(app);
    refresh_details(app);
    update_toolbar_states(app);
    update_menu_state(app);
}

pub fn rebuild_list(app: &mut AppState) {
    if app.list.0.is_null() {
        return;
    }
    let mut tasks: Vec<&Task> = app.store.tasks.iter().filter(|t| app.filter.matches(t)).collect();
    if app.sort_col >= 0 && (app.sort_col as usize) < COLUMN_COUNT {
        let col = app.sort_col as usize;
        let asc = app.sort_asc;
        tasks.sort_by(|a, b| crate::task::compare_tasks(a, b, col, asc));
    } else {
        tasks.sort_by_key(|t| t.id);
    }
    let ids: Vec<u64> = tasks.iter().map(|t| t.id).collect();
    let cells: Vec<[String; COLUMN_COUNT]> = tasks.iter().map(|t| task_cells(t)).collect();
    let selected = app.selected_ids.clone();
    let list = app.list;
    app.rebuilding_list = true;
    unsafe {
        SendMessageW(list, WM_SETREDRAW, Some(WPARAM(0)), Some(LPARAM(0)));
        SendMessageW(list, LVM_DELETEALLITEMS, Some(WPARAM(0)), Some(LPARAM(0)));
        for (row, (id, c)) in ids.iter().zip(cells.iter()).enumerate() {
            lv_insert_row(list, row, *id, c);
        }
        for (row, id) in ids.iter().enumerate() {
            if selected.contains(id) {
                let mut item = LVITEMW {
                    stateMask: LVIS_SELECTED,
                    state: LVIS_SELECTED,
                    ..Default::default()
                };
                SendMessageW(list, LVM_SETITEMSTATE, Some(WPARAM(row)), Some(LPARAM(&mut item as *mut LVITEMW as isize)));
            }
        }
        SendMessageW(list, WM_SETREDRAW, Some(WPARAM(1)), Some(LPARAM(0)));
        let _ = InvalidateRect(Some(list), None, true);
    }
    app.rebuilding_list = false;
    app.lv_rows = ids;
    app.row_cache = cells;
    sync_selection_from_list(app);
    refresh_details(app);
    update_toolbar_states(app);
    update_menu_state(app);
}

/// Update cell texts in place (no re-sort, selection untouched).
pub fn update_list_rows(app: &mut AppState) {
    if app.list.0.is_null() {
        return;
    }
    let list = app.list;
    let mut visible_count = 0usize;
    for t in &app.store.tasks {
        if app.filter.matches(t) {
            visible_count += 1;
        }
    }
    if visible_count != app.lv_rows.len() || visible_count != app.row_cache.len() {
        rebuild_list(app);
        return;
    }
    for (row, id) in app.lv_rows.clone().iter().enumerate() {
        let Some(task) = app.task(*id) else {
            rebuild_list(app);
            return;
        };
        let cells = task_cells(task);
        let cached = &mut app.row_cache[row];
        let mut diff = false;
        for col in 0..COLUMN_COUNT {
            if cached[col] != cells[col] {
                diff = true;
                break;
            }
        }
        if diff {
            for col in 0..COLUMN_COUNT {
                if cached[col] != cells[col] {
                    lv_set_cell(list, row, col, &cells[col]);
                    cached[col] = cells[col].clone();
                }
            }
        }
    }
}

fn list_customdraw(_app_ptr: *mut AppState, lparam: LPARAM) -> LRESULT {
    unsafe {
        let nm = &mut *(lparam.0 as *mut NMLVCUSTOMDRAW);
        let stage = nm.nmcd.dwDrawStage;
        if stage.0 == CDDS_PREPAINT.0 {
            return LRESULT(CDRF_NOTIFYITEMDRAW as isize);
        }
        if stage.0 == CDDS_ITEMPREPAINT.0 {
            return LRESULT(CDRF_NOTIFYSUBITEMDRAW as isize);
        }
        if (stage.0 & CDDS_SUBITEM.0) != 0 && (stage.0 & CDDS_ITEMPREPAINT.0) != 0 {
            let app = &mut *APP_PTR.load(Ordering::Relaxed);
            let row = nm.nmcd.dwItemSpec;
            let col = nm.iSubItem;
            let id = if nm.nmcd.lItemlParam.0 != 0 {
                nm.nmcd.lItemlParam.0 as u64
            } else {
                app.lv_rows.get(row).copied().unwrap_or(0)
            };
            let Some(task) = app.task(id).cloned() else {
                return LRESULT(CDRF_DODEFAULT as isize);
            };
            if col == 3 {
                let selected = (SendMessageW(app.list, LVM_GETITEMSTATE, Some(WPARAM(row)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 as u32 & LVIS_SELECTED.0) != 0;
                draw_progress_cell(nm.nmcd.hdc, &nm.nmcd.rc, &task, &app.fonts, app.dpi, selected);
                return LRESULT(CDRF_SKIPDEFAULT as isize);
            }
            if col == 6 {
                let color = match task.status {
                    TaskStatus::Error => rgb(190, 40, 40),
                    TaskStatus::Complete => rgb(28, 130, 60),
                    TaskStatus::Paused => rgb(170, 105, 10),
                    TaskStatus::Active => rgb(20, 90, 170),
                    _ => rgb(45, 52, 64),
                };
                nm.clrText = color;
                return LRESULT(CDRF_NEWFONT as isize);
            }
            return LRESULT(CDRF_DODEFAULT as isize);
        }
        LRESULT(CDRF_DODEFAULT as isize)
    }
}

fn draw_progress_cell(hdc: HDC, rc: &RECT, task: &Task, fonts: &Fonts, dpi: u32, selected: bool) {
    unsafe {
        let bg = if selected {
            COLORREF(GetSysColor(COLOR_HIGHLIGHT))
        } else {
            rgb(255, 255, 255)
        };
        theme::fill_rect(hdc, rc.left, rc.top, rc.right - rc.left, rc.bottom - rc.top, bg);
        let pad_x = s(dpi, 4);
        let pad_y = s(dpi, 5);
        let bar = RECT {
            left: rc.left + pad_x,
            top: rc.top + pad_y,
            right: rc.right - pad_x,
            bottom: rc.bottom - pad_y,
        };
        let bw = bar.right - bar.left;
        let bh = bar.bottom - bar.top;
        if bw > 4 && bh > 4 {
            // track + border
            theme::fill_rect(hdc, bar.left, bar.top, bw, bh, rgb(198, 204, 214));
            theme::fill_rect(hdc, bar.left + 1, bar.top + 1, bw - 2, bh - 2, rgb(234, 237, 242));
            let pct = task.progress();
            let fill_w = (((bw - 2) as f64) * pct).round() as i32;
            let color = match task.status {
                TaskStatus::Complete => rgb(76, 175, 80),
                TaskStatus::Error => rgb(229, 115, 115),
                TaskStatus::Paused => rgb(245, 183, 77),
                TaskStatus::Active => rgb(66, 133, 244),
                _ => rgb(160, 174, 192),
            };
            if fill_w > 0 {
                theme::fill_rect(hdc, bar.left + 1, bar.top + 1, fill_w, bh - 2, color);
            }
        }
        let text = format!("{:.1}%", task.progress() * 100.0);
        let mut w = wide_no_nul(&text);
        let old = SelectObject(hdc, fonts.ui.into());
        SetBkMode(hdc, TRANSPARENT);
        if selected {
            SetTextColor(hdc, COLORREF(GetSysColor(COLOR_HIGHLIGHTTEXT)));
        } else {
            SetTextColor(hdc, rgb(24, 30, 40));
        }
        let mut r = *rc;
        DrawTextW(
            hdc,
            &mut w,
            &mut r,
            DRAW_TEXT_FORMAT(DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0 | DT_NOPREFIX.0),
        );
        SelectObject(hdc, old);
    }
}

pub fn handle_sort_click(app: &mut AppState, col: usize) {
    if col >= COLUMN_COUNT {
        return;
    }
    if app.sort_col == col as i32 {
        app.sort_asc = !app.sort_asc;
    } else {
        app.sort_col = col as i32;
        app.sort_asc = true;
    }
    app.settings.sort_col = app.sort_col;
    app.settings.sort_asc = app.sort_asc;
    app.settings.save();
    rebuild_list(app);
}

// ---------------------------------------------------------------------------
// Details, status bar, tray, title
// ---------------------------------------------------------------------------

pub fn refresh_details(app: &mut AppState) {
    let now = now_unix();
    let data = match app.selected_ids.first().and_then(|id| app.task(*id)) {
        Some(task) => {
            let states: Vec<PieceState> = if task.num_pieces > 0 {
                piece_states(
                    &task.bitfield,
                    task.num_pieces,
                    task.status == TaskStatus::Active,
                    task.connections,
                    task.completed_length,
                    task.total_length,
                )
            } else {
                let cells = 320usize;
                let pct = task.progress();
                let done = (pct * cells as f64).round() as usize;
                let conns = task.connections.clamp(1, 8) as usize;
                (0..cells)
                    .map(|i| {
                        if i < done {
                            PieceState::Done
                        } else if task.status == TaskStatus::Active && i < done + conns {
                            PieceState::Downloading
                        } else {
                            PieceState::Pending
                        }
                    })
                    .collect()
            };
            let pieces_label = if task.num_pieces > 0 {
                format!("{} × {}", task.num_pieces, format_size(task.piece_length))
            } else {
                "—".to_string()
            };
            DetailsData {
                has_task: true,
                name: task.name.clone(),
                url: task.urls.first().cloned().unwrap_or_default(),
                path: task.effective_path(),
                size: format_size_known(task.total_length),
                completed: format!(
                    "{} ({:.1}%)",
                    format_size(task.completed_length),
                    task.progress() * 100.0
                ),
                progress: format!("{:.1}%", task.progress() * 100.0),
                speed: if task.status == TaskStatus::Active {
                    format_speed(task.speed)
                } else {
                    format_speed(0)
                },
                avg_speed: format_speed(task.average_speed(now)),
                connections: task.connections.to_string(),
                pieces: pieces_label,
                status: task.status_text(),
                gid: task.gid.clone(),
                error: task.error_text(),
                piece_states: states,
            }
        }
        None => DetailsData::default(),
    };
    app.details = data;
    if !app.details_hwnd.0.is_null() {
        unsafe {
            let _ = InvalidateRect(Some(app.details_hwnd), None, false);
        }
    }
}

pub fn refresh_counts(app: &mut AppState) {
    let tasks = &app.store.tasks;
    app.unfinished_count = tasks
        .iter()
        .filter(|t| matches!(t.status, TaskStatus::Active | TaskStatus::Waiting | TaskStatus::Paused))
        .count() as u32;
    app.active_count = count_filter(tasks, Filter::Active) as u32;
    app.completed_count = count_filter(tasks, Filter::Complete) as u32;
}

fn update_statusbar_parts(app: &mut AppState) {
    if app.statusbar.0.is_null() {
        return;
    }
    let (cw, _) = wg::client_size(app.statusbar);
    let dpi = app.dpi;
    let grip = s(dpi, 18);
    let w1 = s(dpi, 96);
    let w2 = s(dpi, 96);
    let w3 = s(dpi, 185);
    let w4 = s(dpi, 170);
    let fixed = w1 + w2 + w3 + w4 + grip;
    let p5 = (cw - grip).max(80);
    let p4 = (p5 - w4).max(60);
    let p3 = (p4 - w3).max(50);
    let p2 = (p3 - w2).max(40);
    let p1 = (p2 - w1).max(30);
    let p0 = (p1 - 80).max(30);
    let _ = fixed;
    // 6 parts: [status text | downloading | completed | total speed | limit | aria2 state]
    let mut parts: [i32; 6] = [p0, p1, p2, p3, p4, cw - 2];
    unsafe {
        SendMessageW(
            app.statusbar,
            SB_SETPARTS,
            Some(WPARAM(6)),
            Some(LPARAM(parts.as_mut_ptr() as isize)),
        );
    }
    let _ = p5;
}

pub fn update_statusbar(app: &mut AppState) {
    if app.statusbar.0.is_null() {
        return;
    }
    update_statusbar_parts(app);
    let dpi = app.dpi;
    let _ = dpi;
    if app.worker_connected {
        if app.aria2_version.is_empty() {
            app.aria2_status_text = t("aria2 已連線").to_string();
        } else {
            app.aria2_status_text = format!("aria2 {}", app.aria2_version);
        }
    } else if app.aria2_error.is_empty() {
        app.aria2_status_text = t("aria2 未連線").to_string();
    } else {
        app.aria2_status_text = app.aria2_error.clone();
    }
    let texts = [
        app.status_text.clone(),
        tf("下載中 {}", &[&app.active_count.to_string()]),
        tf("已完成 {}", &[&app.completed_count.to_string()]),
        tf("總速度 {}", &[&format_speed(app.total_speed)]),
        tf("限速：{}", &[&format_limit_kb(app.settings.max_overall_limit_bytes())]),
    ];
    let sb = app.statusbar;
    for (i, txt) in texts.iter().enumerate() {
        app.status_wide[i] = wide(txt);
    }
    unsafe {
        // SB_SETTEXTW does not copy the string: keep the UTF-16 buffers alive in `status_wide`.
        for (i, buf) in app.status_wide.iter().enumerate().take(5) {
            let _ = SendMessageW(
                sb,
                SB_SETTEXTW,
                Some(WPARAM(i)),
                Some(LPARAM(buf.as_ptr() as isize)),
            );
        }
        // Part 5 (aria2 state) is owner-drawn so the dot can be green/red.
        let _ = SendMessageW(
            sb,
            SB_SETTEXTW,
            Some(WPARAM(5 | (SBT_OWNERDRAW as usize))),
            Some(LPARAM(0)),
        );
        let _ = InvalidateRect(Some(sb), None, false);
    }
}

fn draw_statusbar_item(hdc: HDC, rc: &RECT) {
    let app = unsafe { &mut *APP_PTR.load(Ordering::Relaxed) };
    unsafe {
        let bg = GetSysColorBrush(COLOR_BTNFACE);
        windows::Win32::Graphics::Gdi::FillRect(hdc, rc, bg);
        let dpi = app.dpi;
        let r = s(dpi, 4);
        let cx = rc.left + r + s(dpi, 4);
        let cy = (rc.top + rc.bottom) / 2;
        let color = if app.worker_connected {
            rgb(22, 163, 74)
        } else {
            rgb(220, 38, 38)
        };
        let br = CreateSolidBrush(color);
        let old_br = SelectObject(hdc, br.into());
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        let _ = Ellipse(hdc, cx - r, cy - r, cx + r, cy + r);
        SelectObject(hdc, old_br);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(br.into());
        let trc = RECT {
            left: cx + r + s(dpi, 6),
            top: rc.top + 1,
            right: rc.right - s(dpi, 4),
            bottom: rc.bottom - 1,
        };
        theme::draw_text_ellipsis(hdc, &app.aria2_status_text, &trc, rgb(30, 36, 46), app.fonts.ui);
    }
}

pub fn update_tray_tip(app: &mut AppState) {
    if !app.tray_added {
        return;
    }
    let tip = tf(
        "DL8 — 總速度 {}，下載中 {}，已完成 {}",
        &[
            &format_speed(app.total_speed),
            &app.active_count.to_string(),
            &app.completed_count.to_string(),
        ],
    );
    if tip != app.tray_tip {
        app.tray_tip = tip.clone();
        tray::update_tip(app.hwnd, &tip);
    }
}

pub fn update_title(app: &mut AppState) {
    let title = if app.active_count > 0 {
        format!(
            "DL8 — {} · {}",
            tf("下載中 {}", &[&app.active_count.to_string()]),
            format_speed(app.total_speed)
        )
    } else {
        "DL8".to_string()
    };
    if title != app.last_title {
        app.last_title = title.clone();
        let w = wide(&title);
        unsafe {
            let _ = SetWindowTextW(app.hwnd, PCWSTR(w.as_ptr()));
        }
    }
}

pub fn apply_tray(app: &mut AppState) {
    let want = app.settings.show_tray_icon
        || app.settings.minimize_to_tray
        || app.settings.close_to_tray;
    if want && !app.tray_added {
        let cx = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        let cy = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(16);
        if let Some(hic) = icons::load_icon(app.hinst, ResIcon::App, cx, cy) {
            app.tray_icon = hic;
            let tip = tf(
                "DL8 — 總速度 {}，下載中 {}，已完成 {}",
                &[
                    &format_speed(app.total_speed),
                    &app.active_count.to_string(),
                    &app.completed_count.to_string(),
                ],
            );
            if tray::add(app.hwnd, hic, &tip) {
                app.tray_added = true;
                app.tray_tip = tip;
            } else {
                unsafe {
                    let _ = DestroyIcon(hic);
                }
                app.tray_icon = HICON::default();
            }
        }
    } else if !want && app.tray_added {
        tray::remove(app.hwnd);
        app.tray_added = false;
        app.tray_tip.clear();
        if !app.tray_icon.0.is_null() {
            unsafe {
                let _ = DestroyIcon(app.tray_icon);
            }
            app.tray_icon = HICON::default();
        }
    }
    update_tray_tip(app);
}

pub fn apply_float(app: &mut AppState) {
    if app.settings.show_float {
        if app.float_hwnd.0.is_null() {
            let (dx, dy) = floatwnd::default_position(app.dpi);
            let (x, y) = if app.settings.float_x >= 0 && app.settings.float_y >= 0 {
                (app.settings.float_x, app.settings.float_y)
            } else {
                (dx, dy)
            };
            app.float_hwnd = floatwnd::create(app.hwnd, app.dpi, x, y, app.settings.float_topmost).unwrap_or_default();
            if !app.float_hwnd.0.is_null() {
                app.float_drop_target = crate::ole_drop::register(app.float_hwnd);
                unsafe {
                    let _ = ShowWindow(app.float_hwnd, SW_SHOWNOACTIVATE);
                }
            }
        } else {
            unsafe {
                let _ = SetWindowPos(
                    app.float_hwnd,
                    if app.settings.float_topmost { Some(HWND_TOPMOST) } else { Some(HWND_NOTOPMOST) },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                let _ = ShowWindow(app.float_hwnd, SW_SHOWNOACTIVATE);
                let _ = InvalidateRect(Some(app.float_hwnd), None, false);
            }
        }
    } else if !app.float_hwnd.0.is_null() {
        unsafe {
            let _ = ShowWindow(app.float_hwnd, SW_HIDE);
        }
    }
}

// ---------------------------------------------------------------------------
// Layout & splitters
// ---------------------------------------------------------------------------

pub fn layout_children(app: &mut AppState) {
    let (cw, ch) = wg::client_size(app.hwnd);
    if cw <= 0 || ch <= 0 {
        return;
    }
    let dpi = app.dpi;
    if !app.toolbar.0.is_null() {
        unsafe {
            SendMessageW(app.toolbar, TB_AUTOSIZE, None, None);
        }
        let rc = wg::window_rect(app.toolbar);
        let h = (rc.bottom - rc.top).max(s(dpi, 30));
        app.tb_h = h;
        unsafe {
            let _ = SetWindowPos(app.toolbar, None, 0, 0, cw, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    if !app.statusbar.0.is_null() {
        unsafe {
            let _ = SendMessageW(app.statusbar, WM_SIZE, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        let rc = wg::window_rect(app.statusbar);
        app.sb_h = (rc.bottom - rc.top).max(s(dpi, 22));
    }
    let top = app.tb_h;
    let bottom = (ch - app.sb_h).max(top + 1);
    let content_h = bottom - top;
    let sp = s(dpi, 5);
    let min_tree = s(dpi, 120);
    let max_tree = (cw / 2).max(min_tree);
    app.tree_w = app.tree_w.clamp(min_tree, max_tree);
    let show_tree = app.settings.show_tree;
    let show_details = app.settings.show_details;
    let right_x = if show_tree { app.tree_w + sp } else { 0 };
    let right_w = (cw - right_x).max(1);
    let min_details = s(dpi, 84);
    let max_details = (content_h - s(dpi, 100) - sp).max(min_details);
    if !show_details {
        app.details_h = app.details_h.clamp(min_details, max_details);
    } else {
        app.details_h = app.details_h.clamp(min_details, max_details.max(min_details));
    }
    let list_h = if show_details {
        (content_h - app.details_h - sp).max(s(dpi, 60))
    } else {
        content_h
    };
    unsafe {
        if !app.tree.0.is_null() {
            let _ = ShowWindow(app.tree, if show_tree { SW_SHOW } else { SW_HIDE });
            let _ = SetWindowPos(app.tree, None, 0, top, app.tree_w, content_h, SWP_NOZORDER);
        }
        if !app.list.0.is_null() {
            let _ = SetWindowPos(app.list, None, right_x, top, right_w, list_h, SWP_NOZORDER);
        }
        if !app.details_hwnd.0.is_null() {
            let _ = ShowWindow(app.details_hwnd, if show_details { SW_SHOW } else { SW_HIDE });
            let _ = SetWindowPos(
                app.details_hwnd,
                None,
                right_x,
                top + list_h + sp,
                right_w,
                app.details_h.max(1),
                SWP_NOZORDER,
            );
        }
    }
    update_statusbar_parts(app);
}

fn splitter_hit(app: &AppState, pt: POINT) -> u8 {
    let (cw, ch) = wg::client_size(app.hwnd);
    if cw <= 0 || ch <= 0 {
        return 0;
    }
    let dpi = app.dpi;
    let top = app.tb_h;
    let bottom = ch - app.sb_h;
    let sp = s(dpi, 5);
    let tol = s(dpi, 2);
    if app.settings.show_tree {
        let x = app.tree_w;
        if pt.x >= x - tol && pt.x <= x + sp + tol && pt.y >= top && pt.y <= bottom {
            return 1;
        }
    }
    if app.settings.show_details {
        let x0 = if app.settings.show_tree { app.tree_w + sp } else { 0 };
        let list_h = (bottom - top) - app.details_h - sp;
        let y = top + list_h;
        if pt.x >= x0 && pt.y >= y - tol && pt.y <= y + sp + tol {
            return 2;
        }
    }
    0
}

// ---------------------------------------------------------------------------
// Worker events
// ---------------------------------------------------------------------------

pub fn drain_worker_events(app_ptr: *mut AppState) {
    loop {
        let ev = {
            let app = unsafe { &*app_ptr };
            match &app.worker_queue {
                Some(q) => q.events.lock().ok().and_then(|mut g| g.pop_front()),
                None => None,
            }
        };
        let Some(ev) = ev else { break };
        handle_worker_event(app_ptr, ev);
    }
}

fn handle_worker_event(app_ptr: *mut AppState, ev: WorkerEvent) {
    let app = unsafe { &mut *app_ptr };
    match ev {
        WorkerEvent::Snapshot(snap) => process_snapshot(app_ptr, *snap),
        WorkerEvent::ConnState { connected, version, message } => {
            app.worker_connected = connected;
            if !version.is_empty() {
                app.worker_version = version.clone();
                app.aria2_version = version;
            }
            app.aria2_error = if connected { String::new() } else { message };
            if connected {
                app.status_text = t("已連線至 aria2").to_string();
            } else if !app.aria2_error.is_empty() {
                app.status_text = app.aria2_error.clone();
            }
            update_statusbar(app);
            update_tray_tip(app);
            update_title(app);
            if !app.details_hwnd.0.is_null() {
                unsafe {
                    let _ = InvalidateRect(Some(app.details_hwnd), None, false);
                }
            }
        }
        WorkerEvent::Added { id, gid } => {
            if let Some(mut task) = app.pending_adds.remove(&id) {
                task.gid = gid;
                task.synced = false;
                let name = task.name.clone();
                app.store.tasks.push(task);
                app.selected_ids = vec![id];
                app.status_text = tf("已新增下載：{}", &[&name]);
                app.save_store();
                refresh_counts(app);
                update_tree_counts(app);
                rebuild_list(app);
                update_statusbar(app);
                update_tray_tip(app);
                update_title(app);
                // Select the new row in the list.
                if let Some(row) = app.lv_rows.iter().position(|x| *x == id) {
                    select_only_row(app, row);
                    unsafe {
                        SendMessageW(app.list, LVM_ENSUREVISIBLE, Some(WPARAM(row)), Some(LPARAM(0)));
                    }
                }
            } else if let Some(t) = app.task_mut(id) {
                t.gid = gid;
                t.synced = false;
                app.readd_at.remove(&id);
            }
        }
        WorkerEvent::AddFailed { id, message } => {
            let localized = crate::aria2::describe_error(0, &message);
            if let Some(task) = app.pending_adds.remove(&id) {
                dialogs::msg_error(app.hwnd, &tf("無法新增下載「{}」：{}", &[&task.name, &localized]));
                app.status_text = tf("無法新增下載：{}", &[&localized]);
            } else if let Some(t) = app.task_mut(id) {
                t.status = TaskStatus::Error;
                t.error_code = 0;
                t.error_detail = localized.clone();
                app.readd_at.remove(&id);
                app.status_text = tf("無法重新加入下載：{}", &[&localized]);
                refresh_counts(app);
                update_tree_counts(app);
                rebuild_list(app);
            }
            app.save_store();
            update_statusbar(app);
        }
        WorkerEvent::Restarting(msg) => {
            app.aria2_error = msg.clone();
            app.status_text = msg;
            update_statusbar(app);
        }
        WorkerEvent::Fatal(msg) => {
            app.aria2_error = msg.clone();
            app.status_text = msg.clone();
            update_statusbar(app);
            if !app.fatal_shown {
                app.fatal_shown = true;
                dialogs::msg_error(app.hwnd, &msg);
            }
        }
        WorkerEvent::Log(line) => {
            if app.log_lines.len() > 500 {
                app.log_lines.pop_front();
            }
            app.log_lines.push_back(line);
        }
        WorkerEvent::Stopped => {
            app.worker_connected = false;
            update_statusbar(app);
        }
    }
}

fn process_snapshot(app_ptr: *mut AppState, snap: Snapshot) {
    let app = unsafe { &mut *app_ptr };
    // Global speed comes from the active downloads (zero once everything is stopped).
    app.total_speed = if snap.active.is_empty() { 0 } else { snap.stat.speed() };
    let before: Vec<(u64, TaskStatus, String)> = app
        .store
        .tasks
        .iter()
        .map(|t| (t.id, t.status, t.name.clone()))
        .collect();
    let report = apply_snapshot(&mut app.store.tasks, &snap, &mut app.store.next_id);

    let mut transition = !report.created.is_empty();
    let mut completed_ids: Vec<u64> = report.completed.clone();
    for (id, st, name) in &before {
        if let Some(t) = app.task(*id) {
            if t.status != *st || t.name != *name {
                transition = true;
            }
            if t.status == TaskStatus::Complete && *st != TaskStatus::Complete && !completed_ids.contains(id) {
                completed_ids.push(*id);
            }
        }
    }

    let missing = report.missing.clone();
    for id in missing {
        crate::actions::try_readd(app_ptr, id);
    }

    refresh_counts(app);
    if transition || report.changed {
        rebuild_list(app);
    } else {
        update_list_rows(app);
        refresh_details(app);
    }
    update_tree_counts(app);
    update_toolbar_states(app);
    update_menu_state(app);
    update_statusbar(app);
    update_tray_tip(app);
    update_title(app);
    if !app.float_hwnd.0.is_null() {
        unsafe {
            let _ = InvalidateRect(Some(app.float_hwnd), None, false);
        }
    }

    let now = tick_ms();
    if report.changed || !report.created.is_empty() || snap.stat.active() > 0 {
        if report.changed || now.saturating_sub(app.last_save_ms) >= 2000 {
            app.save_store();
        }
    }

    for id in completed_ids {
        if let Some(task) = app.task(id).cloned() {
            crate::actions::on_task_completed(app_ptr, &task);
        }
    }
}

// ---------------------------------------------------------------------------
// Window procedure
// ---------------------------------------------------------------------------

const WM_GETCOLUMNWIDTH_MSG: u32 = LVM_SETCOLUMNWIDTH - 1;

fn on_create(hwnd: HWND) -> bool {
    let app = unsafe { &mut *app_mut() };
    app.hwnd = hwnd;
    let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
    app.dpi = dpi;
    app.settings.sanitize();
    app.tree_w = s(dpi, app.settings.tree_width);
    app.details_h = s(dpi, app.settings.details_height);
    app.fonts = Fonts::create(dpi);
    app.haccel = build_accel().unwrap_or_default();
    app.main_drop_target = crate::ole_drop::register(hwnd);

    create_toolbar(app);
    create_tree(app);
    create_list(app);
    app.details_hwnd = details::create(hwnd).unwrap_or_default();
    app.statusbar = wg::create_window(
        0,
        w!("msctls_statusbar32"),
        "",
        wg::WS_CHILD | wg::WS_VISIBLE | SBARS_SIZEGRIP,
        0,
        0,
        10,
        10,
        Some(hwnd),
        ID_STATUSBAR as usize,
        None,
    )
    .unwrap_or_default();
    wg::set_font(app.statusbar, app.fonts.ui);

    // Clipboard listener (always registered; behaviour toggled by settings.monitor_clipboard).
    unsafe {
        if AddClipboardFormatListener(hwnd).is_ok() {
            app.clip_listener = true;
        }
        app.clipboard_seq = shell::clipboard_sequence();
    }

    // Tray icon, floating window.
    refresh_counts(app);
    apply_tray(app);
    apply_float(app);

    // Background aria2 worker.
    let exe = match crate::worker::resolve_aria2_exe(&app.settings.aria2_path) {
        Ok(p) => p,
        Err(e) => {
            app.aria2_error = e;
            PathBuf::new()
        }
    };
    let ws = WorkerSettings::from_settings(&app.settings, &exe);
    let (tx, queue, join) = Worker::spawn(hwnd.0 as isize, ws);
    app.worker_tx = Some(tx);
    app.worker_queue = Some(queue);
    app.worker_join = Some(join);

    rebuild_tree(app);
    rebuild_list(app);
    update_tree_counts(app);
    update_statusbar(app);
    update_tray_tip(app);
    update_title(app);
    update_menu_state(app);
    layout_children(app);
    if !app.settings.show_float {
        if !app.float_hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(app.float_hwnd, SW_HIDE);
            }
        }
    }
    true
}

fn on_destroy(hwnd: HWND) {
    let app = unsafe { &mut *app_mut() };
    // Stop the worker and wait for aria2 to exit.
    if let Some(tx) = app.worker_tx.take() {
        let _ = tx.send(Command::Shutdown);
        let start = Instant::now();
        loop {
            let stopped = app
                .worker_queue
                .as_ref()
                .map(|q| q.events.lock().map(|g| g.iter().any(|e| matches!(e, WorkerEvent::Stopped))).unwrap_or(false))
                .unwrap_or(true);
            if stopped || start.elapsed() > Duration::from_secs(10) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if let Some(join) = app.worker_join.take() {
            let _ = join.join();
        }
    }
    app.save_store();
    save_col_widths(app);
    apply_saved_window_settings(app, hwnd);
    app.settings.save();
    if app.clip_listener {
        unsafe {
            let _ = RemoveClipboardFormatListener(hwnd);
        }
        app.clip_listener = false;
    }
    if app.tray_added {
        tray::remove(hwnd);
        app.tray_added = false;
    }
    if !app.tray_icon.0.is_null() {
        unsafe {
            let _ = DestroyIcon(app.tray_icon);
        }
        app.tray_icon = HICON::default();
    }
    if !app.float_hwnd.0.is_null() {
        crate::ole_drop::revoke(app.float_hwnd);
        app.float_drop_target = None;
        unsafe {
            let _ = DestroyWindow(app.float_hwnd);
        }
        app.float_hwnd = HWND::default();
    }
    crate::ole_drop::revoke(hwnd);
    app.main_drop_target = None;
    if app.list_row_il.0 != 0 {
        unsafe {
            let _ = ImageList_Destroy(Some(app.list_row_il));
        }
        app.list_row_il = HIMAGELIST::default();
    }
    icons::destroy_imagelist(app.toolbar_icons);
    app.toolbar_icons = HIMAGELIST::default();
    if !app.haccel.0.is_null() {
        unsafe {
            let _ = DestroyAcceleratorTable(app.haccel);
        }
        app.haccel = HACCEL::default();
    }
    MAIN_HWND.store(0, Ordering::Relaxed);
    unsafe {
        PostQuitMessage(0);
    }
}

fn apply_saved_window_settings(app: &mut AppState, hwnd: HWND) {
    if app.settings.remember_window {
        capture_window_placement(hwnd, &mut app.settings);
    } else {
        app.settings.window_placement = None;
    }
    let dpi = app.dpi.max(1) as f64;
    app.settings.tree_width = ((app.tree_w as f64) * 96.0 / dpi).round() as i32;
    app.settings.details_height = ((app.details_h as f64) * 96.0 / dpi).round() as i32;
}

fn show_main_window(app: &mut AppState) {
    unsafe {
        let _ = ShowWindow(app.hwnd, SW_SHOWNORMAL);
        let _ = ShowWindow(app.hwnd, SW_RESTORE);
        let _ = SetForegroundWindow(app.hwnd);
    }
}

fn client_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam.0 & 0xFFFF) as i16 as i32,
        y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
    }
}

unsafe extern "system" fn main_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app_ptr = APP_PTR.load(Ordering::Relaxed);
    if app_ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app = &mut *app_ptr;
    match msg {
        WM_CREATE => {
            if on_create(hwnd) {
                LRESULT(0)
            } else {
                LRESULT(-1)
            }
        }
        WM_SIZE => {
            if !app.hwnd.0.is_null() {
                layout_children(app);
            }
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            mmi.ptMinTrackSize = POINT {
                x: s(app.dpi, 900),
                y: s(app.dpi, 560),
            };
            LRESULT(0)
        }
        WM_SETFOCUS => {
            if !app.list.0.is_null() {
                let _ = SetFocus(Some(app.list));
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => {
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let hdc = HDC(wparam.0 as *mut c_void);
            let brush = GetSysColorBrush(COLOR_BTNFACE);
            windows::Win32::Graphics::Gdi::FillRect(hdc, &rc, brush);
            LRESULT(1)
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u32;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let lp = HWND(lparam.0 as *mut c_void);
            if !app.statusbar.0.is_null() && lp == app.statusbar {
                if id == ID_STATUSBAR as u32 {
                    // Status bar clicks: HIWORD(wParam) is the part index.
                    let part = code;
                    if part == 4 {
                        crate::actions::show_limit_popup(app_ptr);
                    } else if part == 5 {
                        crate::actions::on_command(app_ptr, CMD_ARIA2_LOG);
                    }
                }
                return LRESULT(0);
            }
            if lp.0.is_null() || lp == app.toolbar {
                crate::actions::on_command(app_ptr, id);
                return LRESULT(0);
            }
            LRESULT(0)
        }
        WM_NOTIFY => {
            let hdr = &*(lparam.0 as *const NMHDR);
            if hdr.hwndFrom == app.list {
                match hdr.code {
                    LVN_ITEMCHANGED => {
                        if !app.rebuilding_list {
                            let before = app.selected_ids.clone();
                            sync_selection_from_list(app);
                            if app.selected_ids != before {
                                refresh_details(app);
                                update_toolbar_states(app);
                                update_menu_state(app);
                            }
                        }
                        return LRESULT(0);
                    }
                    LVN_COLUMNCLICK => {
                        let nm = &*(lparam.0 as *const NMLISTVIEW);
                        handle_sort_click(app, nm.iSubItem.max(0) as usize);
                        return LRESULT(0);
                    }
                    LVN_GETINFOTIPW => {
                        let nm = &mut *(lparam.0 as *mut NMLVGETINFOTIPW);
                        if nm.cchTextMax > 0 && !nm.pszText.0.is_null() {
                            let id = if nm.lParam.0 != 0 {
                                nm.lParam.0 as u64
                            } else {
                                app.lv_rows.get(nm.iItem.max(0) as usize).copied().unwrap_or(0)
                            };
                            let mut text = String::new();
                            if let Some(t) = app.task(id) {
                                text = format!(
                                    "{}\n{}\n{}",
                                    t.name,
                                    t.urls.first().cloned().unwrap_or_default(),
                                    t.effective_path()
                                );
                            }
                            let units: Vec<u16> = text.encode_utf16().take(nm.cchTextMax as usize - 1).collect();
                            for (i, u) in units.iter().enumerate() {
                                *nm.pszText.0.add(i) = *u;
                            }
                            *nm.pszText.0.add(units.len()) = 0;
                        }
                        return LRESULT(0);
                    }
                    NM_CUSTOMDRAW => return list_customdraw(app_ptr, lparam),
                    NM_DBLCLK => {
                        crate::actions::on_list_dblclick(app_ptr);
                        return LRESULT(0);
                    }
                    NM_RCLICK => {
                        let nm = &*(lparam.0 as *const NMITEMACTIVATE);
                        crate::actions::on_list_rclick(app_ptr, nm.ptAction);
                        return LRESULT(0);
                    }
                    _ => {}
                }
            } else if hdr.hwndFrom == app.tree {
                if hdr.code == TVN_SELCHANGEDW {
                    let nm = &*(lparam.0 as *const NMTREEVIEWW);
                    let tag = nm.itemNew.lParam.0 as isize;
                    if let Some(f) = tag_to_filter(tag) {
                        if f != app.filter {
                            app.filter = f;
                            app.selected_ids.clear();
                            rebuild_list(app);
                        }
                    }
                    return LRESULT(0);
                }
            } else if !app.list.0.is_null() {
                let header = HWND(SendMessageW(app.list, LVM_GETHEADER, None, None).0 as *mut c_void);
                if hdr.hwndFrom == header && hdr.code == HDN_ENDTRACKW {
                    save_col_widths(app);
                    return LRESULT(0);
                }
            }
            LRESULT(0)
        }
        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            if dis.CtlID == ID_STATUSBAR as u32 {
                draw_statusbar_item(dis.hDC, &dis.rcItem);
                return LRESULT(1);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit_test = (lparam.0 & 0xFFFF) as u32;
            if hit_test == HTCLIENT as u32 && app.drag_splitter == 0 {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = ScreenToClient(hwnd, &mut pt);
                let hit = splitter_hit(app, pt);
                if hit != 0 {
                    let cursor = LoadCursorW(None, if hit == 1 { IDC_SIZEWE } else { IDC_SIZENS }).unwrap_or_default();
                    SetCursor(Some(cursor));
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let pt = client_point(lparam);
            let hit = splitter_hit(app, pt);
            if hit != 0 {
                app.drag_splitter = hit;
                SetCapture(hwnd);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            if app.drag_splitter != 0 {
                let pt = client_point(lparam);
                let (cw, ch) = wg::client_size(hwnd);
                let dpi = app.dpi;
                let sp = s(dpi, 5);
                let top = app.tb_h;
                let bottom = ch - app.sb_h;
                if app.drag_splitter == 1 {
                    let min_tree = s(dpi, 120);
                    let max_tree = (cw / 2).max(min_tree);
                    app.tree_w = (pt.x - sp / 2).clamp(min_tree, max_tree);
                } else {
                    let content_h = bottom - top;
                    let min_det = s(dpi, 84);
                    let max_det = (content_h - s(dpi, 100) - sp).max(min_det);
                    let new_h = bottom - (pt.y + sp / 2);
                    app.details_h = new_h.clamp(min_det, max_det);
                }
                layout_children(app);
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONUP => {
            if app.drag_splitter != 0 {
                ReleaseCapture();
                app.drag_splitter = 0;
                let dpi = app.dpi.max(1) as f64;
                app.settings.tree_width = ((app.tree_w as f64) * 96.0 / dpi).round() as i32;
                app.settings.details_height = ((app.details_h as f64) * 96.0 / dpi).round() as i32;
                app.settings.save();
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_APP_WORKER => {
            drain_worker_events(app_ptr);
            LRESULT(0)
        }
        WM_APP_TRAY => {
            crate::actions::on_tray_event(app_ptr, lparam);
            LRESULT(0)
        }
        WM_APP_SHOW_MAIN | CMD_SHOW_MAIN => {
            show_main_window(app);
            LRESULT(0)
        }
        WM_APP_FLOAT_MOVED => {
            if !app.float_hwnd.0.is_null() {
                let rc = wg::window_rect(app.float_hwnd);
                app.settings.float_x = rc.left;
                app.settings.float_y = rc.top;
                app.settings.save();
            }
            LRESULT(0)
        }
        WM_APP_RUN_STARTUP => {
            let items = std::mem::take(&mut app.startup_items);
            if !items.is_empty() {
                crate::actions::handle_external_items(app_ptr, items);
            }
            LRESULT(0)
        }
        WM_APP_EXTERNAL => {
            let items = std::mem::take(&mut app.pending_external);
            let auto_items = std::mem::take(&mut app.pending_external_auto);
            if !items.is_empty() {
                crate::actions::handle_external_items(app_ptr, items);
            }
            if !auto_items.is_empty() {
                crate::actions::handle_external_items_auto(app_ptr, auto_items);
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            let cds = &*(lparam.0 as *const COPYDATASTRUCT);
            if (cds.dwData == 0x3844_4C31 || cds.dwData == 0x3844_4C32)
                && !cds.lpData.is_null()
                && cds.cbData >= 2
            {
                let auto = cds.dwData == 0x3844_4C32;
                let units = std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2);
                let text = String::from_utf16_lossy(units);
                for item in text.split('\n') {
                    let item = item.trim().trim_end_matches('\0').to_string();
                    if !item.is_empty() {
                        if auto {
                            app.pending_external_auto.push(item);
                        } else {
                            app.pending_external.push(item);
                        }
                    }
                }
                // Handle asynchronously so the sending (second) instance is not blocked by a
                // modal dialog opened in response.
                let _ = PostMessageW(Some(hwnd), WM_APP_EXTERNAL, WPARAM(0), LPARAM(0));
            }
            LRESULT(1)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut c_void);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                let mut buf = vec![0u16; len as usize + 1];
                let n = DragQueryFileW(hdrop, i, Some(&mut buf));
                buf.truncate(n as usize);
                app.pending_external.push(from_wide_buf(&buf));
            }
            DragFinish(hdrop);
            if !app.pending_external.is_empty() {
                let _ = PostMessageW(Some(hwnd), WM_APP_EXTERNAL, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            crate::actions::on_clipboard_update(app_ptr);
            LRESULT(0)
        }
        WM_SYSCOMMAND => {
            let sc = wparam.0 & 0xFFF0;
            if sc == SC_MINIMIZE as usize && app.settings.minimize_to_tray && app.tray_added {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            // Close-to-tray applies to the close button and Alt+F4 (WM_CLOSE), not to File → Exit
            // (CMD_EXIT sets exiting=true before posting WM_CLOSE).
            if app.settings.close_to_tray && app.tray_added && !app.exiting {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                app.status_text = t("已最小化到系統匣").to_string();
                update_statusbar(app);
                return LRESULT(0);
            }
            if app.settings.confirm_exit_active && app.unfinished_count > 0 {
                let msg = tf(
                    "仍有 {} 個未完成的下載，確定要結束 DL8 嗎？\n未完成的下載會保留，下次開啟時可繼續。",
                    &[&app.unfinished_count.to_string()],
                );
                if !dialogs::msg_confirm(hwnd, &msg) {
                    app.exiting = false;
                    return LRESULT(0);
                }
            }
            app.exiting = true;
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                app.exiting = true;
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            on_destroy(hwnd);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Settings application & relabel (called from the Options dialog)
// ---------------------------------------------------------------------------

/// Apply settings edited in the Options dialog (OK or Apply). Also called with clipboard/CLI
/// changes. Must run on the UI thread. Returns an error (and leaves the settings untouched) when
/// Chrome integration was requested but could not be registered.
pub fn apply_settings_from_dialog(owner: HWND, new_settings: Settings) -> Result<(), String> {
    let p = APP_PTR.load(Ordering::Relaxed);
    if p.is_null() {
        return Ok(());
    }
    let app = unsafe { &mut *p };
    let old = app.settings.clone();
    let mut new = new_settings;
    new.sanitize();
    crate::chrome::apply_chrome_integration(new.chrome_integration)?;
    let lang_changed = new.language != old.language;
    app.settings = new.clone();
    app.settings.save();
    if lang_changed {
        set_lang(Lang::from_u8(new.language));
        relabel_ui(app);
    }
    apply_tray(app);
    apply_float(app);
    layout_children(app);
    refresh_details(app);
    update_tree_counts(app);
    update_statusbar(app);
    update_tray_tip(app);
    update_title(app);
    update_menu_state(app);
    update_toolbar_states(app);
    let exe = crate::worker::resolve_aria2_exe(&new.aria2_path).unwrap_or_else(|_| PathBuf::new());
    let ws = WorkerSettings::from_settings(&new, &exe);
    app.send(Command::Settings(Box::new(ws)));
    let _ = owner;
    Ok(())
}

/// Rebuild all localised UI text after the language changed.
fn relabel_ui(app: &mut AppState) {
    let hwnd = app.hwnd;
    unsafe {
        let new_menu = build_menu();
        let old_menu = app.menu;
        let _ = SetMenu(hwnd, Some(new_menu));
        app.menu = new_menu;
        if !old_menu.0.is_null() {
            let _ = DestroyMenu(old_menu);
        }
        // Accelerators stay the same; toolbar is recreated with the new labels.
        if !app.toolbar.0.is_null() {
            let _ = DestroyWindow(app.toolbar);
            app.toolbar = HWND::default();
        }
        let _ = DrawMenuBar(hwnd);
    }
    create_toolbar(app);
    rebuild_tree(app);
    update_list_headers(app);
    app.last_title.clear();
    app.status_text = t("就緒").to_string();
    update_title(app);
    rebuild_list(app);
    update_toolbar_states(app);
    update_menu_state(app);
    update_statusbar(app);
    update_tray_tip(app);
    if !app.float_hwnd.0.is_null() {
        unsafe {
            let _ = InvalidateRect(Some(app.float_hwnd), None, true);
        }
    }
    layout_children(app);
}

// ---------------------------------------------------------------------------
// Public helpers for dialogs & other modules
// ---------------------------------------------------------------------------

/// Queue OLE-dropped URLs/files for asynchronous processing via `WM_APP_EXTERNAL` (called from
/// the drop target while the OLE drag loop is still on the stack).
pub fn queue_external_items(items: Vec<String>) {
    if items.is_empty() {
        return;
    }
    let p = APP_PTR.load(Ordering::Relaxed);
    if p.is_null() {
        return;
    }
    let app = unsafe { &mut *p };
    app.pending_external.extend(items);
    unsafe {
        let _ = PostMessageW(Some(app.hwnd), WM_APP_EXTERNAL, WPARAM(0), LPARAM(0));
    }
}

/// Paths dropped onto the main window or floating window.
pub fn handle_dropped_paths(paths: Vec<String>) {
    let p = APP_PTR.load(Ordering::Relaxed);
    if p.is_null() {
        return;
    }
    crate::actions::handle_external_items(p, paths);
}

/// Histogram of tasks used by tests/tools (keeps `COLUMN_COUNT` referenced).
#[allow(dead_code)]
pub fn column_count() -> usize {
    COLUMN_COUNT
}
