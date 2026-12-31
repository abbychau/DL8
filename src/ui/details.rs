//! Details panel below the download list: textual properties plus the piece grid.

use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, InvalidateRect, SelectObject, COLOR_WINDOW, HDC, DT_END_ELLIPSIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::aria2::PieceState;
use crate::commands::ID_DETAILS;
use crate::i18n::t;
use crate::ui::theme::{draw_text_ellipsis, draw_text_flags, fill_rect, rgb, s, Fonts};

pub const CLASS_NAME: &str = "Dl8Details";

const GRID_COLS: usize = 40;
const GRID_ROWS: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct DetailsData {
    pub has_task: bool,
    pub name: String,
    pub url: String,
    pub path: String,
    pub size: String,
    pub completed: String,
    pub progress: String,
    pub speed: String,
    pub avg_speed: String,
    pub connections: String,
    pub pieces: String,
    pub status: String,
    pub gid: String,
    pub error: String,
    pub piece_states: Vec<PieceState>,
}

pub fn register(hinst: windows::Win32::Foundation::HINSTANCE) -> bool {
    let name = crate::util::wide(CLASS_NAME);
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW,
        lpfnWndProc: Some(wndproc),
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(
            (COLOR_WINDOW.0 + 1) as usize as *mut std::ffi::c_void,
        ),
        lpszClassName: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    unsafe { RegisterClassExW(&wc) != 0 }
}

pub fn create(parent: HWND) -> Option<HWND> {
    let class = crate::util::wide(CLASS_NAME);
    crate::ui::widgets::create_window(
        crate::ui::widgets::WS_EX_CLIENTEDGE,
        PCWSTR(class.as_ptr()),
        "",
        crate::ui::widgets::WS_CHILD
            | crate::ui::widgets::WS_VISIBLE
            | crate::ui::widgets::WS_CLIPSIBLINGS,
        0,
        0,
        10,
        10,
        Some(parent),
        ID_DETAILS as usize,
        None,
    )
}

fn line_label(hdc: HDC, text: &str, x: i32, y: i32, w: i32, h: i32, fonts: &Fonts) {
    let rc = RECT { left: x, top: y, right: x + w, bottom: y + h };
    draw_text_ellipsis(hdc, text, &rc, rgb(100, 110, 125), fonts.ui);
}

fn line_value(hdc: HDC, text: &str, x: i32, y: i32, w: i32, h: i32, fonts: &Fonts, color: windows::Win32::Foundation::COLORREF) {
    let rc = RECT { left: x, top: y, right: x + w, bottom: y + h };
    draw_text_ellipsis(hdc, text, &rc, color, fonts.ui);
}

fn paint(hwnd: HWND, dpi: u32, fonts: &Fonts) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let (cw, ch) = crate::ui::widgets::client_size(hwnd);
        if cw <= 0 || ch <= 0 {
            let _ = EndPaint(hwnd, &ps);
            return;
        }
        let mem = CreateCompatibleDC(Some(hdc));
        let bmp = CreateCompatibleBitmap(hdc, cw, ch);
        let old_bmp = SelectObject(mem, bmp.into());

        let bg = rgb(250, 251, 253);
        let text = rgb(24, 30, 40);
        fill_rect(mem, 0, 0, cw, ch, bg);
        fill_rect(mem, 0, 0, cw, 1, rgb(214, 220, 228));

        let parent = GetParent(hwnd).unwrap_or_default();
        let data: DetailsData = crate::app::with_app(parent, |app| app.details.clone()).unwrap_or_default();

        let pad = s(dpi, 8);
        let line_h = s(dpi, 19);
        let label_w = s(dpi, 66);
        let grid_w = (cw * 34 / 100).clamp(s(dpi, 220), s(dpi, 340));
        let info_w = (cw - grid_w - pad * 3).max(10);
        let col_w = info_w / 2;

        if !data.has_task {
            let rc = RECT { left: pad, top: pad, right: cw - pad, bottom: ch - pad };
            let mut r = rc;
            draw_text_flags(
                mem,
                t("未選取任務"),
                &r,
                rgb(120, 130, 145),
                fonts.ui,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
            let _ = &mut r;
        } else {
            let col1: [(&str, &str); 7] = [
                (t("檔名"), &data.name),
                (t("網址"), &data.url),
                (t("儲存路徑"), &data.path),
                (t("大小"), &data.size),
                (t("已完成"), &data.completed),
                (t("進度"), &data.progress),
                (t("狀態"), &data.status),
            ];
            let col2: [(&str, &str); 6] = [
                (t("速度"), &data.speed),
                (t("平均速度"), &data.avg_speed),
                (t("連線數"), &data.connections),
                (t("分片數"), &data.pieces),
                (t("GID"), &data.gid),
                (t("錯誤訊息"), &data.error),
            ];
            let rows = 7;
            let avail_h = ch - pad * 2;
            let lh = line_h.min(avail_h / rows).max(s(dpi, 13));
            for (i, (k, v)) in col1.iter().enumerate() {
                let y = pad + i as i32 * lh;
                line_label(mem, k, pad, y, label_w, lh, fonts);
                let vx = pad + label_w + s(dpi, 4);
                let vw = (col_w - label_w - s(dpi, 10)).max(10);
                let color = if *k == t("錯誤") && !v.is_empty() { rgb(190, 40, 40) } else { text };
                line_value(mem, v, vx, y, vw, lh, fonts, color);
            }
            let x2 = pad + col_w + s(dpi, 6);
            for (i, (k, v)) in col2.iter().enumerate() {
                let y = pad + i as i32 * lh;
                line_label(mem, k, x2, y, label_w, lh, fonts);
                let vx = x2 + label_w + s(dpi, 4);
                let vw = (col_w - label_w - s(dpi, 10)).max(10);
                let color = if *k == t("錯誤訊息") && !v.is_empty() { rgb(190, 40, 40) } else { text };
                line_value(mem, v, vx, y, vw, lh, fonts, color);
            }

            // ---- piece grid --------------------------------------------------------------
            let gx = cw - pad - grid_w;
            let title = format!("{}  ({})", t("分片圖"), data.pieces);
            let title_rc = RECT {
                left: gx,
                top: pad / 2,
                right: cw - pad,
                bottom: pad / 2 + s(dpi, 18),
            };
            draw_text_flags(
                mem,
                &title,
                &title_rc,
                rgb(70, 80, 95),
                fonts.bold,
                DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
            );

            let grid_top = pad / 2 + s(dpi, 22);
            let grid_h = (ch - grid_top - pad).max(8);
            let cell_w = (grid_w - s(dpi, 2)) / GRID_COLS as i32;
            let cell_h = (grid_h - s(dpi, 2)) / GRID_ROWS as i32;
            let cell = cell_w.min(cell_h).max(2);
            let used_w = cell * GRID_COLS as i32;
            let used_h = cell * GRID_ROWS as i32;
            let ox = gx + ((grid_w - used_w) / 2).max(0);
            let oy = grid_top + ((grid_h - used_h) / 2).max(0);
            let gap = if cell >= s(dpi, 8) { 1 } else { 0 };

            let cells = GRID_COLS * GRID_ROWS;
            let n = data.piece_states.len();
            let br_done = CreateSolidBrush(rgb(46, 160, 67));
            let br_dl = CreateSolidBrush(rgb(245, 158, 11));
            let br_pending = CreateSolidBrush(rgb(190, 202, 218));
            let br_empty = CreateSolidBrush(rgb(238, 241, 246));
            for idx in 0..cells {
                let (cx, cy) = (
                    ox + (idx % GRID_COLS) as i32 * cell,
                    oy + (idx / GRID_COLS) as i32 * cell,
                );
                let rc = RECT {
                    left: cx,
                    top: cy,
                    right: cx + cell - gap,
                    bottom: cy + cell - gap,
                };
                let brush = if n == 0 {
                    br_empty
                } else if idx < n {
                    match data.piece_states[idx] {
                        PieceState::Done => br_done,
                        PieceState::Downloading => br_dl,
                        PieceState::Pending => br_pending,
                    }
                } else {
                    br_empty
                };
                windows::Win32::Graphics::Gdi::FillRect(mem, &rc, brush);
            }
            let _ = DeleteObject(br_done.into());
            let _ = DeleteObject(br_dl.into());
            let _ = DeleteObject(br_pending.into());
            let _ = DeleteObject(br_empty.into());

            if ch >= s(dpi, 142) {
                let ly = ch - s(dpi, 15);
                let mut lx = gx;
                let legend = [
                    (rgb(46, 160, 67), t("已下載")),
                    (rgb(245, 158, 11), t("下載中")),
                    (rgb(190, 202, 218), t("未下載")),
                ];
                for (color, label) in legend {
                    let br = CreateSolidBrush(color);
                    let rc = RECT {
                        left: lx,
                        top: ly + s(dpi, 3),
                        right: lx + s(dpi, 9),
                        bottom: ly + s(dpi, 12),
                    };
                    windows::Win32::Graphics::Gdi::FillRect(mem, &rc, br);
                    let _ = DeleteObject(br.into());
                    let trc = RECT {
                        left: lx + s(dpi, 12),
                        top: ly - s(dpi, 2),
                        right: lx + s(dpi, 64),
                        bottom: ly + s(dpi, 15),
                    };
                    draw_text_ellipsis(mem, label, &trc, rgb(90, 100, 115), fonts.small);
                    lx += s(dpi, 62);
                }
            }
        }

        let _ = BitBlt(hdc, 0, 0, cw, ch, Some(mem), 0, 0, SRCCOPY);
        SelectObject(mem, old_bmp);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let parent = unsafe { GetParent(hwnd).unwrap_or_default() };
            let info = crate::app::with_app(parent, |app| {
                (app.dpi, &app.fonts as *const Fonts as usize)
            });
            if let Some((dpi, fonts_ptr)) = info {
                if fonts_ptr != 0 {
                    let fonts = unsafe { &*(fonts_ptr as *const Fonts) };
                    paint(hwnd, dpi, fonts);
                    return LRESULT(0);
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

