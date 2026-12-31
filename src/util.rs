//! Small shared helpers (UTF-16 conversion, DPI scaling, time).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

/// NUL-terminated UTF-16 buffer for Win32 calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 buffer without a trailing NUL (for buffer lengths passed separately).
pub fn wide_no_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

pub fn wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

/// Read a NUL-terminated UTF-16 buffer that may have extra capacity.
pub fn from_wide_buf(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Strip the `\\?\` verbatim prefix that canonicalisation adds on Windows.
pub fn strip_verbatim(p: &str) -> String {
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{}", rest)
    } else if let Some(rest) = p.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        p.to_string()
    }
}

/// Scale a 96-DPI logical pixel value for the given DPI.
pub fn sdpi(dpi: u32, px: i32) -> i32 {
    ((px as f32) * (dpi as f32) / 96.0).round() as i32
}

/// Current Unix time in seconds.
pub fn now_unix() -> i64 {
    chrono::Local::now().timestamp()
}


/// Milliseconds since the process tick counter started (monotonic).
pub fn tick_ms() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() }
}
