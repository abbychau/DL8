//! DPI helpers and GDI fonts.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, DrawTextW, FillRect, HFONT, SetBkMode, SetTextColor, SelectObject,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS,
    OUT_DEFAULT_PRECIS,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DRAW_TEXT_FORMAT, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD,
    TRANSPARENT,
};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, HDC};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};

use crate::util::wide;

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

/// Scale a 96-DPI logical pixel value for `dpi`.
pub fn s(dpi: u32, px: i32) -> i32 {
    crate::util::sdpi(dpi, px)
}

pub fn create_font(face: &str, pt: f32, dpi: u32, weight: u32, italic: bool) -> Option<HFONT> {
    let height = -((pt * dpi as f32 / 72.0).round() as i32);
    let face_w = wide(face);
    let hf = unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight as i32,
            italic as u32,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(face_w.as_ptr()),
        )
    };
    if hf.0.is_null() {
        None
    } else {
        Some(hf)
    }
}

fn make_font(face: &str, pt: f32, weight: u32, italic: bool, dpi: u32) -> HFONT {
    // Try the preferred CJK-capable face first, then fall back to Segoe UI.
    create_font(face, pt, dpi, weight, italic)
        .or_else(|| create_font("Segoe UI", pt, dpi, weight, italic))
        .unwrap_or_default()
}

/// Font palette for the whole application, scaled to the main window DPI.
pub struct Fonts {
    pub ui: HFONT,
    pub bold: HFONT,
    pub italic: HFONT,
    pub small: HFONT,
    pub large: HFONT,
    pub large_bold: HFONT,
    pub mono: HFONT,
}

pub const UI_FACE: &str = "Microsoft JhengHei UI";

impl Fonts {
    pub fn create(dpi: u32) -> Fonts {
        let face = UI_FACE;
        Fonts {
            ui: make_font(face, 9.0, FW_NORMAL.0, false, dpi),
            bold: make_font(face, 9.0, FW_SEMIBOLD.0, false, dpi),
            italic: make_font(face, 9.0, FW_NORMAL.0, true, dpi),
            small: make_font(face, 8.0, FW_NORMAL.0, false, dpi),
            large: make_font(face, 10.5, FW_NORMAL.0, false, dpi),
            large_bold: make_font(face, 10.5, FW_SEMIBOLD.0, false, dpi),
            mono: make_font("Consolas", 9.0, FW_NORMAL.0, false, dpi),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in [
                self.ui, self.bold, self.italic, self.small, self.large, self.large_bold, self.mono,
            ] {
                if !f.0.is_null() {
                    let _ = DeleteObject(f.into());
                }
            }
        }
    }
}

/// Virtual screen width/height (used for default floating-window placement).
pub fn virtual_screen_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) }
}

/// Fill a rectangle with a solid colour.
pub fn fill_rect(hdc: HDC, x: i32, y: i32, w: i32, h: i32, color: COLORREF) {
    if w <= 0 || h <= 0 {
        return;
    }
    unsafe {
        let br = CreateSolidBrush(color);
        let rc = RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        FillRect(hdc, &rc, br);
        let _ = DeleteObject(br.into());
    }
}

/// Draw text clipped to `rc` with full control over `DrawTextW` flags.
pub fn draw_text_flags(
    hdc: HDC,
    text: &str,
    rc: &RECT,
    color: COLORREF,
    font: HFONT,
    flags: DRAW_TEXT_FORMAT,
) {
    if text.is_empty() || rc.right <= rc.left || rc.bottom <= rc.top {
        return;
    }
    let mut w = crate::util::wide_no_nul(text);
    unsafe {
        let old = SelectObject(hdc, font.into());
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, color);
        let mut r = *rc;
        DrawTextW(hdc, &mut w, &mut r, flags);
        SelectObject(hdc, old);
    }
}

/// Draw single-line text clipped to `rc` (with optional ellipsis). Returns nothing.
pub fn draw_text_line(
    hdc: HDC,
    text: &str,
    rc: &RECT,
    color: COLORREF,
    font: HFONT,
    flags: DRAW_TEXT_FORMAT,
) {
    draw_text_flags(hdc, text, rc, color, font, flags);
}

/// Draw text with `DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX`.
pub fn draw_text_ellipsis(hdc: HDC, text: &str, rc: &RECT, color: COLORREF, font: HFONT) {
    draw_text_line(
        hdc,
        text,
        rc,
        color,
        font,
        DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX,
    );
}
