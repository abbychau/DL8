//! Chrome native messaging host for DL8.
//!
//! Chrome starts this executable with a length-prefixed JSON protocol on stdin/stdout. It forwards
//! URLs to the running DL8 window through WM_COPYDATA (launching dl8.exe if necessary) and replies
//! with a small JSON result. It is registered by Options -> 整合 -> Chrome 整合.

#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::io::{Read, Write};
use std::time::Duration;

use serde_json::{json, Value};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WIN32_ERROR, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
    REG_VALUE_TYPE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, SendMessageTimeoutW, SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOWNORMAL,
    SEND_MESSAGE_TIMEOUT_FLAGS,
};

const WM_COPYDATA: u32 = 0x004A;
const SMTO_ABORTIFHUNG: SEND_MESSAGE_TIMEOUT_FLAGS = SEND_MESSAGE_TIMEOUT_FLAGS(0x0002);
const COPYDATA_TEXT: usize = 0x3844_4C31;
const COPYDATA_AUTO_ADD: usize = 0x3844_4C32;
const MAX_MESSAGE: usize = 4 * 1024 * 1024;

fn read_message<R: Read>(r: &mut R) -> std::io::Result<Option<Value>> {
    let mut len_buf = [0u8; 4];
    match r.read_exact(&mut len_buf) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_MESSAGE {
        return Ok(None);
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    let value = serde_json::from_slice(&buf).unwrap_or(Value::Null);
    Ok(Some(value))
}

fn write_message<W: Write>(w: &mut W, value: &Value) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(value).unwrap_or_else(|_| b"{\"ok\":false}".to_vec());
    w.write_all(&(bytes.len() as u32).to_le_bytes())?;
    w.write_all(&bytes)?;
    w.flush()
}

fn find_main() -> Option<HWND> {
    unsafe { FindWindowW(w!("Dl8MainWindow"), None).ok() }
}

fn ensure_main() -> Option<HWND> {
    if let Some(h) = find_main() {
        return Some(h);
    }
    let exe = std::env::current_exe().ok()?;
    let gui = exe.parent()?.join("dl8.exe");
    if !gui.is_file() {
        return None;
    }
    std::process::Command::new(&gui)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    for _ in 0..160 {
        std::thread::sleep(Duration::from_millis(50));
        if let Some(h) = find_main() {
            return Some(h);
        }
    }
    None
}

fn read_hkcu_dword(path: &str, value: &str) -> Option<u32> {
    let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let name_w: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut key = HKEY::default();
        let rc = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path_w.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        );
        if rc != WIN32_ERROR(0) {
            return None;
        }
        let mut ty = REG_VALUE_TYPE(0);
        let mut data = [0u8; 4];
        let mut cb = 4u32;
        let rc = RegQueryValueExW(
            key,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut ty),
            Some(data.as_mut_ptr()),
            Some(&mut cb),
        );
        let _ = RegCloseKey(key);
        if rc == WIN32_ERROR(0) && ty == REG_DWORD && cb == 4 {
            Some(u32::from_le_bytes(data))
        } else {
            None
        }
    }
}

/// Whether DL8's burst guard is enabled. Defaults to true if the setting is missing.
fn chrome_burst_guard_enabled() -> bool {
    read_hkcu_dword("Software\\DL8\\Settings", "ChromeBurstGuard")
        .map(|v| v != 0)
        .unwrap_or(true)
}

fn forward(items: &[String], auto_add: bool) -> Result<(), String> {
    if items.is_empty() {
        return Err("no URL supplied".to_string());
    }
    let hwnd = ensure_main().ok_or_else(|| "DL8 is not running and dl8.exe could not be started".to_string())?;
    let text = items.join("\n");
    let units: Vec<u16> = text.encode_utf16().collect();
    let cds = COPYDATASTRUCT {
        dwData: if auto_add { COPYDATA_AUTO_ADD } else { COPYDATA_TEXT },
        cbData: (units.len() * 2) as u32,
        lpData: units.as_ptr() as *mut c_void,
    };
    let mut result: usize = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&cds as *const COPYDATASTRUCT as isize),
            SMTO_ABORTIFHUNG,
            3000,
            Some(&mut result),
        )
    };
    if ok.0 == 0 {
        Err("DL8 did not respond".to_string())
    } else if result == 0 {
        Err("DL8 rejected the request".to_string())
    } else {
        Ok(())
    }
}

fn main() {
    let mut stdin = std::io::stdin().lock();
    let mut stdout = std::io::stdout().lock();
    let Some(msg) = read_message(&mut stdin).ok().flatten() else {
        return;
    };
    let action = msg.get("action").and_then(|v| v.as_str()).unwrap_or("");
    let reply = match action {
        "ping" => json!({
            "ok": true,
            "app": "DL8",
            "version": env!("CARGO_PKG_VERSION"),
            "host": "dl8-nmhost",
            // True only when the GUI process is actually running (its main window exists).
            "running": find_main().is_some(),
        }),
        "launch" => match ensure_main() {
            Some(h) => {
                // Start DL8 if needed, or restore an existing (possibly hidden-to-tray) window.
                unsafe {
                    let _ = ShowWindow(h, SW_RESTORE);
                    let _ = ShowWindow(h, SW_SHOWNORMAL);
                    let _ = SetForegroundWindow(h);
                }
                json!({ "ok": true, "running": true })
            }
            None => json!({ "ok": false, "error": "dl8.exe was not found next to dl8-nmhost.exe or could not be started" }),
        },
        "status" => json!({ "ok": true, "running": find_main().is_some() }),
        "config" => json!({ "ok": true, "chrome_burst_guard": chrome_burst_guard_enabled() }),
        "add" => {
            let url = msg.get("url").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
            if url.is_empty() {
                json!({ "ok": false, "error": "missing url" })
            } else {
                match forward(std::slice::from_ref(&url), true) {
                    Ok(()) => json!({ "ok": true, "forwarded": true }),
                    Err(e) => json!({ "ok": false, "error": e }),
                }
            }
        }
        _ => json!({ "ok": false, "error": "unknown action" }),
    };
    let _ = write_message(&mut stdout, &reply);
}
