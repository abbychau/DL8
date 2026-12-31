//! System tray icon (`Shell_NotifyIconW`) helpers.

use std::mem::size_of;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_RESPECT_QUIET_TIME,
    NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{HICON, WM_APP};

use crate::commands::{TRAY_ICON_ID, WM_APP_TRAY};

fn copy_into(dst: &mut [u16], text: &str) {
    let units: Vec<u16> = text.encode_utf16().take(dst.len().saturating_sub(1)).collect();
    for (d, s) in dst.iter_mut().zip(units.iter()) {
        *d = *s;
    }
    if units.len() < dst.len() {
        dst[units.len()] = 0;
    }
}

/// Add the tray icon. `tip` should be <= 127 characters.
pub fn add(hwnd: HWND, hicon: HICON, tip: &str) -> bool {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: hicon,
        ..Default::default()
    };
    copy_into(&mut nid.szTip, tip);
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid).as_bool() }
}

pub fn update_tip(hwnd: HWND, tip: &str) -> bool {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_TIP,
        ..Default::default()
    };
    copy_into(&mut nid.szTip, tip);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
}

pub fn update_icon(hwnd: HWND, hicon: HICON) -> bool {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_ICON,
        hIcon: hicon,
        ..Default::default()
    };
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
}

pub fn remove(hwnd: HWND) -> bool {
    let nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    unsafe { Shell_NotifyIconW(NIM_DELETE, &nid).as_bool() }
}

/// Show a balloon notification.
pub fn balloon(hwnd: HWND, title: &str, body: &str) -> bool {
    let mut nid = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO | NIIF_RESPECT_QUIET_TIME,
        ..Default::default()
    };
    copy_into(&mut nid.szInfoTitle, title);
    copy_into(&mut nid.szInfo, body);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool() }
}

/// Marker so the WM_APP base stays referenced (the callback message is derived from it).
#[allow(dead_code)]
pub const TRAY_CALLBACK_BASE: u32 = WM_APP;
