//! Chrome integration: registers the native messaging host (`com.dl8.nmhost`) for the current
//! user, writes the bundled Chrome extension (MV3) to a stable folder and can remove everything
//! again. The extension intercepts Chrome downloads and context-menu link clicks and sends them
//! to `dl8-nmhost.exe`, which hands the URL to the running DL8 window.

use std::fs;
use std::path::PathBuf;

use windows::Win32::System::Registry::KEY_READ;

use crate::i18n::{t, tf};
use crate::settings::Key;

pub const REPO_URL: &str = "https://github.com/abbychau/DL8";
pub const SITE_URL: &str = "https://abbychau.github.io/DL8/";
pub const CHROME_NM_HOST: &str = "com.dl8.nmhost";
/// Extension ID derived from the `key` in `chrome-extension/manifest.json`.
pub const CHROME_EXTENSION_ID: &str = "oldiiegaabmngjnkeoekmepddfoklmdg";
const CHROME_NM_KEY: &str = "Software\\Google\\Chrome\\NativeMessagingHosts\\com.dl8.nmhost";

const EXT_MANIFEST: &str = include_str!("../chrome-extension/manifest.json");
const EXT_BACKGROUND: &str = include_str!("../chrome-extension/background.js");
const EXT_POPUP_HTML: &str = include_str!("../chrome-extension/popup.html");
const EXT_POPUP_JS: &str = include_str!("../chrome-extension/popup.js");
const EXT_ICON16: &[u8] = include_bytes!("../assets/brand/icon16.png");
const EXT_ICON48: &[u8] = include_bytes!("../assets/brand/icon48.png");
const EXT_ICON128: &[u8] = include_bytes!("../assets/brand/icon128.png");

/// `%LOCALAPPDATA%\DL8\chrome`
pub fn chrome_root() -> PathBuf {
    crate::task::data_dir().join("chrome")
}

/// Folder that the user loads as an unpacked extension in Chrome.
pub fn extension_dir() -> PathBuf {
    chrome_root().join("extension")
}

/// Native messaging host manifest read by Chrome.
pub fn nm_manifest_path() -> PathBuf {
    chrome_root().join("com.dl8.nmhost.json")
}

/// `dl8-nmhost.exe` next to the running `dl8.exe`.
pub fn nm_host_exe() -> PathBuf {
    crate::settings::exe_dir().join("dl8-nmhost.exe")
}

/// Write (or refresh) the bundled extension files into `%LOCALAPPDATA%\DL8\chrome\extension`.
pub fn write_extension_files() -> Result<(), String> {
    let dir = extension_dir();
    let icons = dir.join("icons");
    fs::create_dir_all(&icons).map_err(|e| tf("無法寫入 Chrome 擴充功能檔案：{}", &[&e.to_string()]))?;
    let write = |path: PathBuf, data: &[u8]| -> Result<(), String> {
        fs::write(&path, data).map_err(|e| tf("無法寫入 Chrome 擴充功能檔案：{}", &[&e.to_string()]))
    };
    write(dir.join("manifest.json"), EXT_MANIFEST.as_bytes())?;
    write(dir.join("background.js"), EXT_BACKGROUND.as_bytes())?;
    write(dir.join("popup.html"), EXT_POPUP_HTML.as_bytes())?;
    write(dir.join("popup.js"), EXT_POPUP_JS.as_bytes())?;
    write(icons.join("icon16.png"), EXT_ICON16)?;
    write(icons.join("icon48.png"), EXT_ICON48)?;
    write(icons.join("icon128.png"), EXT_ICON128)?;
    Ok(())
}

/// Register the native messaging host for Chrome (HKCU), write its manifest and the extension.
pub fn register_chrome_integration() -> Result<(), String> {
    let host = nm_host_exe();
    if !host.is_file() {
        return Err(tf(
            "找不到 Chrome 原生訊息主機：{}。請確認 dl8-nmhost.exe 與 dl8.exe 位於同一資料夾。",
            &[&host.to_string_lossy()],
        ));
    }
    write_extension_files()?;
    let manifest = serde_json::json!({
        "name": CHROME_NM_HOST,
        "description": "DL8 native messaging host",
        "path": host.to_string_lossy(),
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{}/", CHROME_EXTENSION_ID)],
    });
    let manifest_path = nm_manifest_path();
    let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    fs::write(&manifest_path, bytes).map_err(|e| tf("無法寫入 Chrome 擴充功能檔案：{}", &[&e.to_string()]))?;
    let key = Key::create_cur(CHROME_NM_KEY)
        .ok_or_else(|| t("無法寫入 Chrome 原生訊息主機的登錄設定。").to_string())?;
    if !key.set_sz("", &manifest_path.to_string_lossy()) {
        return Err(t("無法寫入 Chrome 原生訊息主機的登錄設定。").to_string());
    }
    Ok(())
}

/// Remove DL8's native messaging host registration, manifest and written extension files.
pub fn unregister_chrome_integration() {
    let _ = crate::settings::delete_cur_subtree(CHROME_NM_KEY);
    let _ = fs::remove_file(nm_manifest_path());
    let _ = fs::remove_dir_all(chrome_root());
}

/// Enable or disable Chrome integration. Disabling never touches other programs' registry keys.
pub fn apply_chrome_integration(enabled: bool) -> Result<(), String> {
    if enabled {
        register_chrome_integration()
    } else {
        unregister_chrome_integration();
        Ok(())
    }
}

pub struct ChromeStatus {
    pub registered: bool,
    pub host_found: bool,
    pub extension_written: bool,
}

pub fn status() -> ChromeStatus {
    let host_found = nm_host_exe().is_file();
    let registered = Key::open_cur(CHROME_NM_KEY, KEY_READ)
        .and_then(|k| k.get_sz(""))
        .map(|p| !p.is_empty() && std::path::Path::new(&p).is_file())
        .unwrap_or(false);
    let extension_written = extension_dir().join("manifest.json").is_file();
    ChromeStatus {
        registered,
        host_found,
        extension_written,
    }
}

/// Human-readable status shown on the Chrome integration options page.
pub fn status_text(enabled: bool) -> String {
    if !enabled {
        return t("未啟用").to_string();
    }
    let st = status();
    if st.registered && st.host_found {
        tf(
            "已啟用 · 原生訊息主機已註冊 · 擴充功能 ID：{}",
            &[CHROME_EXTENSION_ID],
        )
    } else if !st.host_found {
        tf("已啟用，但找不到 dl8-nmhost.exe：{}", &[&nm_host_exe().to_string_lossy()])
    } else {
        t("已啟用（請按「套用」或「確定」完成註冊）").to_string()
    }
}

/// Make sure the extension files exist and open the extension folder in Explorer.
pub fn open_extension_folder() -> Result<(), String> {
    write_extension_files()?;
    let dir = extension_dir();
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map_err(|e| tf("無法開啟資料夾：{}", &[&e.to_string()]))?;
    Ok(())
}
