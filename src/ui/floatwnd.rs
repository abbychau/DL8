//! Floating drop window (classic download-manager style): small always-on-top panel showing the total speed and
//! active count. Draggable, click to show the main window, accepts dropped URLs / torrent files.

use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EndPaint,
    InvalidateRect, SelectObject, COLOR_WINDOW, DT_END_ELLIPSIS, DT_NOPREFIX, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commands::*;
use crate::i18n::{t, tf};
use crate::ui::theme::{draw_text_flags, fill_rect, rgb, s, Fonts};
use crate::util::from_wide_buf;

pub const CLASS_NAME: &str = "Dl8Float";
pub const FLOAT_W: i32 = 212;
pub const FLOAT_H: i32 = 76;
const WM_MOUSELEAVE: u32 = 0x02A3;

pub fn register(hinst: windows::Win32::Foundation::HINSTANCE) -> bool {
    let name = crate::util::wide(CLASS_NAME);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(wndproc),
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_HAND).unwrap_or_default() },
        hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
            (COLOR_WINDOW.0 + 1) as usize as *mut std::ffi::c_void,
        ),
        lpszClassName: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) != 0 }
}

/// Create the floating window for the current DPI / settings.
pub fn create(owner: HWND, dpi: u32, x: i32, y: i32, topmost: bool) -> Option<HWND> {
    let class = crate::util::wide(CLASS_NAME);
    let ex = crate::ui::widgets::WS_EX_TOOLWINDOW | if topmost { crate::ui::widgets::WS_EX_TOPMOST } else { 0 };
    let hwnd = crate::ui::widgets::create_window(
        ex,
        PCWSTR(class.as_ptr()),
        "DL8",
        crate::ui::widgets::WS_POPUP | crate::ui::widgets::WS_CLIPSIBLINGS,
        x,
        y,
        s(dpi, FLOAT_W),
        s(dpi, FLOAT_H),
        Some(owner),
        0,
        None,
    )?;
    unsafe {
        DragAcceptFiles(hwnd, true);
    }
    Some(hwnd)
}

/// Default position: bottom-right corner of the primary work area.
pub fn default_position(dpi: u32) -> (i32, i32) {
    let mut work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut std::ffi::c_void),
            Default::default(),
        );
    }
    (
        work.right - s(dpi, FLOAT_W) - s(dpi, 20),
        work.bottom - s(dpi, FLOAT_H) - s(dpi, 20),
    )
}

fn paint(hwnd: HWND) {
    unsafe {
        let main = crate::app::main_hwnd();
        let Some(info) = crate::app::with_app(main, |app| {
            (
                app.dpi,
                &app.fonts as *const Fonts as usize,
                crate::task::format_speed(app.total_speed),
                app.active_count,
                app.completed_count,
                app.float_hover,
                app.settings.float_topmost,
            )
        }) else {
            return;
        };
        let (dpi, fonts_ptr, speed_text, active, completed, hover, topmost) = info;
        let fonts = &*(fonts_ptr as *const Fonts);
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let (cw, ch) = crate::ui::widgets::client_size(hwnd);
        if cw <= 0 || ch <= 0 {
            let _ = EndPaint(hwnd, &ps);
            return;
        }
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, cw, ch);
        let old = SelectObject(mem, bmp.into());

        let base = if hover { rgb(54, 132, 226) } else { rgb(38, 118, 214) };
        let top = if hover { rgb(88, 160, 242) } else { rgb(64, 142, 234) };
        let border = rgb(24, 84, 168);
        fill_rect(mem, 0, 0, cw, ch, border);
        fill_rect(mem, 1, 1, cw - 2, ch - 2, base);
        fill_rect(mem, 1, 1, cw - 2, s(dpi, 27), top);

        let pad = s(dpi, 8);
        let white = rgb(255, 255, 255);
        let soft = rgb(214, 232, 255);

        // Row 1: brand + drop hint.
        let r1 = RECT { left: pad, top: s(dpi, 3), right: pad + s(dpi, 66), bottom: s(dpi, 26) };
        draw_text_flags(mem, "DL8", &r1, white, fonts.large_bold, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
        let hint_rc = RECT { left: pad + s(dpi, 56), top: s(dpi, 4), right: cw - pad, bottom: s(dpi, 26) };
        draw_text_flags(
            mem,
            t("拖放連結到此"),
            &hint_rc,
            soft,
            fonts.small,
            DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        // Row 2: big total speed.
        let r2 = RECT { left: pad, top: s(dpi, 28), right: cw - pad, bottom: s(dpi, 52) };
        let speed_line = format!("{}  {}", t("總速度"), speed_text);
        draw_text_flags(
            mem,
            &speed_line,
            &r2,
            white,
            fonts.large_bold,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        // Row 3: active / completed counts.
        let r3 = RECT { left: pad, top: s(dpi, 52), right: cw - pad, bottom: ch - s(dpi, 3) };
        let counts = tf(
            "下載中 {}　已完成 {}",
            &[&active.to_string(), &completed.to_string()],
        );
        draw_text_flags(
            mem,
            &counts,
            &r3,
            soft,
            fonts.ui,
            DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
        );

        if topmost {
            let pin = RECT { left: cw - s(dpi, 24), top: s(dpi, 52), right: cw - pad, bottom: ch - s(dpi, 3) };
            draw_text_flags(mem, "▲", &pin, soft, fonts.small, DT_SINGLELINE | DT_VCENTER | DT_RIGHT | DT_NOPREFIX);
        }

        let _ = BitBlt(hdc, 0, 0, cw, ch, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(hwnd, &ps);
    }
}

/// Mutable drag state kept in the window's GWLP_USERDATA (heap boxed).
struct DragState {
    dragging: bool,
    moved: bool,
    start_cursor: POINT,
    start_wnd: POINT,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DragState;
    match msg {
        WM_NCCREATE => {
            let st = Box::new(DragState {
                dragging: false,
                moved: false,
                start_cursor: POINT::default(),
                start_wnd: POINT::default(),
            });
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_NCDESTROY => {
            if !state_ptr.is_null() {
                drop(Box::from_raw(state_ptr));
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        _ => {}
    }
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let main = crate::app::main_hwnd();
            let _ = crate::app::with_app(main, |app| {
                if !app.float_hover {
                    app.float_hover = true;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            });
            if !state_ptr.is_null() && (*state_ptr).dragging {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let dx = pt.x - (*state_ptr).start_cursor.x;
                let dy = pt.y - (*state_ptr).start_cursor.y;
                if dx.abs() > 3 || dy.abs() > 3 {
                    (*state_ptr).moved = true;
                }
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    (*state_ptr).start_wnd.x + dx,
                    (*state_ptr).start_wnd.y + dy,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let main = crate::app::main_hwnd();
            let _ = crate::app::with_app(main, |app| {
                if app.float_hover {
                    app.float_hover = false;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let mut rc = RECT::default();
            let _ = GetWindowRect(hwnd, &mut rc);
            if !state_ptr.is_null() {
                let st = &mut *state_ptr;
                st.dragging = true;
                st.moved = false;
                st.start_cursor = pt;
                st.start_wnd = POINT { x: rc.left, y: rc.top };
            }
            SetCapture(hwnd);
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut tme);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            if !state_ptr.is_null() {
                let st = &mut *state_ptr;
                st.dragging = false;
                if st.moved {
                    let main = crate::app::main_hwnd();
                    let _ = PostMessageW(Some(main), WM_APP_FLOAT_MOVED, WPARAM(0), LPARAM(0));
                } else {
                    // Single click shows the main window (double click also arrives here first).
                    let main = crate::app::main_hwnd();
                    let _ = PostMessageW(Some(main), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let main = crate::app::main_hwnd();
            let _ = PostMessageW(Some(main), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            show_float_menu(hwnd);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut std::ffi::c_void);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                let mut buf = vec![0u16; len as usize + 1];
                let n = DragQueryFileW(hdrop, i, Some(&mut buf));
                buf.truncate(n as usize);
                paths.push(from_wide_buf(&buf));
            }
            DragFinish(hdrop);
            crate::app::handle_dropped_paths(paths);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn show_float_menu(hwnd: HWND) {
    unsafe {
        let main = crate::app::main_hwnd();
        let menu = CreatePopupMenu().unwrap_or_default();
        let add = |id: u32, label: &str| {
            let w = crate::util::wide(label);
            let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
        };
        add(CMD_SHOW_MAIN, t("顯示主視窗"));
        add(CMD_ADD, t("新增下載…"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_RESUME_ALL, t("全部開始"));
        add(CMD_PAUSE_ALL, t("全部暫停"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_TOGGLE_FLOAT, t("隱藏懸浮窗"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if cmd.0 != 0 {
            let _ = PostMessageW(Some(main), WM_COMMAND, WPARAM(cmd.0 as usize), LPARAM(0));
        }
    }
}

