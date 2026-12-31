//! Native Win32 control helpers shared by the main window and the modal dialogs.

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::theme::{s, Fonts};
use crate::util::{from_wide_buf, wide};

// Raw style bits (kept as u32 to avoid repeating typed-newtype casts everywhere).
pub const WS_CHILD: u32 = 0x4000_0000;
pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_CLIPCHILDREN: u32 = 0x0200_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_HSCROLL: u32 = 0x0010_0000;
pub const WS_BORDER: u32 = 0x0080_0000;
pub const WS_GROUP: u32 = 0x0002_0000;
pub const WS_DISABLED: u32 = 0x0800_0000;
pub const WS_POPUP: u32 = 0x8000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_THICKFRAME: u32 = 0x0004_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
pub const WS_OVERLAPPEDWINDOW: u32 = 0x00CF_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x0000_0200;
pub const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
pub const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
pub const WS_EX_APPWINDOW: u32 = 0x0004_0000;
pub const WS_EX_ACCEPTFILES: u32 = 0x0000_0010;
pub const WS_EX_CONTROLPARENT: u32 = 0x0001_0000;

pub const SS_LEFT: u32 = 0x0000;
pub const SS_CENTER: u32 = 0x0001;
pub const SS_RIGHT: u32 = 0x0002;
pub const SS_LEFTNOWORDWRAP: u32 = 0x000C;
pub const SS_NOPREFIX: u32 = 0x0080;
pub const SS_SUNKEN: u32 = 0x1000;
pub const SS_ENDELLIPSIS: u32 = 0x4000;

pub const ES_MULTILINE: u32 = 0x0004;
pub const ES_AUTOVSCROLL: u32 = 0x0040;
pub const ES_AUTOHSCROLL: u32 = 0x0080;
pub const ES_READONLY: u32 = 0x0800;
pub const ES_WANTRETURN: u32 = 0x1000;
pub const ES_NUMBER: u32 = 0x2000;
pub const ES_PASSWORD: u32 = 0x0020;

pub const BS_PUSHBUTTON: u32 = 0;
pub const BS_DEFPUSHBUTTON: u32 = 1;
pub const BS_AUTOCHECKBOX: u32 = 3;
pub const BS_AUTORADIOBUTTON: u32 = 9;
pub const BS_GROUPBOX: u32 = 7;
pub const BS_MULTILINE: u32 = 0x2000;

pub const CBS_DROPDOWNLIST: u32 = 3;
pub const CBS_HASSTRINGS: u32 = 0x0200;

pub const WM_SETTEXT_W: u32 = 0x000C;
pub const WM_GETTEXT_W: u32 = 0x000D;
pub const WM_GETTEXTLENGTH_W: u32 = 0x000E;
pub const BM_GETCHECK_W: u32 = 0x00F0;
pub const BM_SETCHECK_W: u32 = 0x00F1;
pub const BST_CHECKED: usize = 1;
pub const CB_ADDSTRING_W: u32 = 0x0143;
pub const CB_SETCURSEL_W: u32 = 0x014E;
pub const CB_GETCURSEL_W: u32 = 0x0147;
pub const CB_GETLBTEXT_W: u32 = 0x0148;
pub const CB_GETLBTEXTLEN_W: u32 = 0x0149;
pub const EM_SETLIMITTEXT_W: u32 = 0x00C5;
pub const EM_SETSEL_W: u32 = 0x00B1;

pub fn wstyle(bits: u32) -> WINDOW_STYLE {
    WINDOW_STYLE(bits)
}
pub fn wex(bits: u32) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(bits)
}

pub fn hinst() -> windows::Win32::Foundation::HINSTANCE {
    unsafe {
        GetModuleHandleW(None)
            .map(|h| windows::Win32::Foundation::HINSTANCE(h.0))
            .unwrap_or_default()
    }
}

pub fn create_window(
    ex: u32,
    class: PCWSTR,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    parent: Option<HWND>,
    id: usize,
    param: Option<*const c_void>,
) -> Option<HWND> {
    let tw = wide(text);
    unsafe {
        CreateWindowExW(
            wex(ex),
            class,
            PCWSTR(tw.as_ptr()),
            wstyle(style),
            x,
            y,
            w,
            h,
            parent,
            if id == 0 { None } else { Some(HMENU(id as *mut c_void)) },
            Some(hinst()),
            param,
        )
        .ok()
    }
}

pub fn send(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe { SendMessageW(hwnd, msg, Some(wp), Some(lp)) }
}

pub fn set_font(hwnd: HWND, font: windows::Win32::Graphics::Gdi::HFONT) {
    if !font.0.is_null() {
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
}

pub fn get_text(hwnd: HWND) -> String {
    unsafe {
        let len = SendMessageW(hwnd, WM_GETTEXTLENGTH_W, None, None).0 as usize;
        if len == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len + 2];
        SendMessageW(
            hwnd,
            WM_GETTEXT_W,
            Some(WPARAM(buf.len())),
            Some(LPARAM(buf.as_mut_ptr() as isize)),
        );
        from_wide_buf(&buf)
    }
}

pub fn set_text(hwnd: HWND, text: &str) {
    let w = wide(text);
    unsafe {
        let _ = SendMessageW(
            hwnd,
            WM_SETTEXT_W,
            Some(WPARAM(0)),
            Some(LPARAM(w.as_ptr() as isize)),
        );
    }
}

pub fn get_text_i32(hwnd: HWND) -> Option<i32> {
    let s = get_text(hwnd);
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        t.parse::<i32>().ok()
    }
}

pub fn checked(hwnd: HWND) -> bool {
    send(hwnd, BM_GETCHECK_W, WPARAM(0), LPARAM(0)).0 as usize == BST_CHECKED
}

pub fn set_checked(hwnd: HWND, on: bool) {
    send(
        hwnd,
        BM_SETCHECK_W,
        WPARAM(if on { BST_CHECKED } else { 0 }),
        LPARAM(0),
    );
}

pub fn enable(hwnd: HWND, on: bool) {
    unsafe {
        let _ = EnableWindow(hwnd, on);
    }
}

pub fn set_visible(hwnd: HWND, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if on { SW_SHOW } else { SW_HIDE });
    }
}

pub fn client_size(hwnd: HWND) -> (i32, i32) {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    (rc.right - rc.left, rc.bottom - rc.top)
}

pub fn window_rect(hwnd: HWND) -> RECT {
    let mut rc = RECT::default();
    unsafe {
        let _ = GetWindowRect(hwnd, &mut rc);
    }
    rc
}

/// Center `dlg` over `owner` (or the primary monitor work area when `owner` is absent).
pub fn center_over(dlg: HWND, owner: HWND) {
    let d = window_rect(dlg);
    let (dw, dh) = (d.right - d.left, d.bottom - d.top);
    let mut work = RECT {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&mut work as *mut RECT as *mut c_void),
            Default::default(),
        );
    }
    let o = if !owner.0.is_null() {
        window_rect(owner)
    } else {
        work
    };
    let mut x = o.left + ((o.right - o.left) - dw) / 2;
    let mut y = o.top + ((o.bottom - o.top) - dh) / 2;
    x = x.clamp(work.left, (work.right - dw).max(work.left));
    y = y.clamp(work.top, (work.bottom - dh).max(work.top));
    unsafe {
        let _ = SetWindowPos(
            dlg,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Add a string to a combo box and return its index.
pub fn combo_add(hwnd: HWND, text: &str) -> usize {
    let w = wide(text);
    send(hwnd, CB_ADDSTRING_W, WPARAM(0), LPARAM(w.as_ptr() as isize)).0 as usize
}

pub fn combo_sel(hwnd: HWND) -> Option<usize> {
    let i = send(hwnd, CB_GETCURSEL_W, WPARAM(0), LPARAM(0)).0;
    if i < 0 {
        None
    } else {
        Some(i as usize)
    }
}

pub fn combo_set_sel(hwnd: HWND, idx: usize) {
    send(hwnd, CB_SETCURSEL_W, WPARAM(idx), LPARAM(0));
}

// ---------------------------------------------------------------------------
// Dialog construction helper
// ---------------------------------------------------------------------------

/// Builds a modal dialog's client window and its child controls using logical (96-DPI) pixels.
pub struct DialogUi {
    pub dpi: u32,
    pub fonts: Fonts,
    /// HWNDs of hint labels drawn in grey (checked in WM_CTLCOLORSTATIC).
    pub gray_labels: std::cell::RefCell<std::collections::HashSet<isize>>,
    pub gray_edits: std::cell::RefCell<std::collections::HashSet<isize>>,
    /// Custom background brush matching the tab body colour (0 = use COLOR_BTNFACE).
    pub page_brush: std::cell::Cell<isize>,
}

impl Drop for DialogUi {
    fn drop(&mut self) {
        let h = self.page_brush.get();
        if h != 0 {
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::DeleteObject(
                    windows::Win32::Graphics::Gdi::HGDIOBJ(h as *mut c_void),
                );
            }
        }
    }
}

impl DialogUi {
    pub fn new(dpi: u32) -> DialogUi {
        DialogUi {
            dpi,
            fonts: Fonts::create(dpi),
            gray_labels: std::cell::RefCell::new(std::collections::HashSet::new()),
            gray_edits: std::cell::RefCell::new(std::collections::HashSet::new()),
            page_brush: std::cell::Cell::new(0),
        }
    }

    /// Sample the tab control's body colour by rendering it into a memory DC and use a solid
    /// brush of that colour for static/button backgrounds, so labels and check boxes blend into
    /// the tab page instead of showing grey rectangles.
    pub fn adopt_tab_background(&self, tab: HWND) {
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
            FillRect, GetDC, GetPixel, ReleaseDC, SelectObject, HGDIOBJ,
        };
        if tab.0.is_null() {
            return;
        }
        unsafe {
            let mut rc = RECT::default();
            if GetClientRect(tab, &mut rc).is_err() || rc.right <= 8 || rc.bottom <= 8 {
                return;
            }
            let (w, h) = (rc.right, rc.bottom);
            let screen = GetDC(Some(tab));
            if screen.0.is_null() {
                return;
            }
            let mem = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, HGDIOBJ(bmp.0));
            let sentinel = CreateSolidBrush(COLORREF(0x00FF_00FF));
            let full = RECT { left: 0, top: 0, right: w, bottom: h };
            FillRect(mem, &full, sentinel);
            let _ = DeleteObject(HGDIOBJ(sentinel.0));
            // WM_PRINTCLIENT (0x0318) with PRF_CLIENT (0x0004) paints only the tab body.
            let _ = SendMessageW(tab, 0x0318, Some(WPARAM(mem.0 as usize)), Some(LPARAM(0x0004)));
            let px = GetPixel(mem, w / 2, h - 6).0 & 0x00FF_FFFF;
            let _ = SelectObject(mem, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(mem);
            let _ = ReleaseDC(Some(tab), screen);
            let color = if px == 0x00FF_00FF || px == 0x00FF_FFFF || px == 0 {
                0x00F9_F9F9
            } else {
                px
            };
            let brush = CreateSolidBrush(COLORREF(color));
            let old_brush = self.page_brush.replace(brush.0 as isize);
            if old_brush != 0 {
                let _ = DeleteObject(HGDIOBJ(old_brush as *mut c_void));
            }
        }
    }

    /// WM_CTLCOLORSTATIC / WM_CTLCOLOREDIT handling shared by all dialogs.
    pub fn ctlcolor(&self, wparam: WPARAM, lparam: LPARAM, is_edit: bool) -> LRESULT {
        use windows::Win32::Graphics::Gdi::{
            GetSysColorBrush, SetBkMode, SetTextColor, COLOR_BTNFACE, COLOR_WINDOW, HDC, TRANSPARENT,
        };
        let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
        let key = lparam.0 as isize;
        unsafe {
            if is_edit {
                return LRESULT(GetSysColorBrush(COLOR_WINDOW).0 as isize);
            }
            SetBkMode(hdc, TRANSPARENT);
            if self.gray_labels.borrow().contains(&key) {
                SetTextColor(hdc, crate::ui::theme::rgb(90, 100, 116));
            }
            let custom = self.page_brush.get();
            if custom != 0 {
                LRESULT(custom)
            } else {
                LRESULT(GetSysColorBrush(COLOR_BTNFACE).0 as isize)
            }
        }
    }

    pub fn s(&self, px: i32) -> i32 {
        s(self.dpi, px)
    }

    /// Create a caption-only modal-style popup with the given logical client size.
    pub fn create_popup(
        &self,
        class: PCWSTR,
        title: &str,
        client_w: i32,
        client_h: i32,
        owner: HWND,
        style_extra: u32,
        ex_extra: u32,
        param: *const c_void,
    ) -> Option<HWND> {
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | style_extra;
        let ex = WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT | ex_extra;
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: self.s(client_w),
            bottom: self.s(client_h),
        };
        unsafe {
            let _ = AdjustWindowRectEx(&mut rc, wstyle(style), false, wex(ex));
        }
        let hwnd = create_window(
            ex,
            class,
            title,
            style,
            0,
            0,
            rc.right - rc.left,
            rc.bottom - rc.top,
            Some(owner),
            0,
            Some(param),
        )?;
        center_over(hwnd, owner);
        Some(hwnd)
    }

    fn place(&self, parent: HWND, class: PCWSTR, text: &str, style: u32, ex: u32, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
        let hwnd = create_window(
            ex,
            class,
            text,
            WS_CHILD | WS_VISIBLE | style,
            self.s(x),
            self.s(y),
            self.s(w),
            self.s(h),
            Some(parent),
            id,
            None,
        )
        .unwrap_or_default();
        set_font(hwnd, self.fonts.ui);
        hwnd
    }

    pub fn label(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.place(parent, windows::core::w!("STATIC"), text, SS_LEFT | SS_NOPREFIX, 0, x, y, w, h, 0)
    }

    pub fn label_right(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.place(parent, windows::core::w!("STATIC"), text, SS_RIGHT | SS_NOPREFIX, 0, x, y, w, h, 0)
    }

    pub fn label_gray(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        let hwnd = self.label(parent, text, x, y, w, h);
        set_font(hwnd, self.fonts.small);
        if !hwnd.0.is_null() {
            self.gray_labels.borrow_mut().insert(hwnd.0 as isize);
        }
        hwnd
    }

    pub fn label_wrap(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.place(parent, windows::core::w!("STATIC"), text, SS_LEFT | SS_NOPREFIX, 0, x, y, w, h, 0)
    }

    pub fn group(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32) -> HWND {
        self.place(parent, windows::core::w!("BUTTON"), text, BS_GROUPBOX, 0, x, y, w, h, 0)
    }

    pub fn button(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, id: usize, default: bool) -> HWND {
        let style = if default { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON } | WS_TABSTOP;
        self.place(parent, windows::core::w!("BUTTON"), text, style, 0, x, y, w, h, id)
    }

    pub fn checkbox(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
        self.place(parent, windows::core::w!("BUTTON"), text, BS_AUTOCHECKBOX | WS_TABSTOP, 0, x, y, w, h, id)
    }

    pub fn radio(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
        self.place(parent, windows::core::w!("BUTTON"), text, BS_AUTORADIOBUTTON | WS_TABSTOP, 0, x, y, w, h, id)
    }

    pub fn edit(&self, parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, id: usize, multiline: bool, readonly: bool) -> HWND {
        let mut style = WS_TABSTOP | ES_AUTOHSCROLL;
        if multiline {
            style = ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL | WS_TABSTOP;
        }
        if readonly {
            style |= ES_READONLY;
        }
        let hwnd = self.place(parent, windows::core::w!("EDIT"), text, style, WS_EX_CLIENTEDGE, x, y, w, h, id);
        set_font(hwnd, self.fonts.ui);
        hwnd
    }

    pub fn combo(&self, parent: HWND, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
        let hwnd = self.place(
            parent,
            windows::core::w!("COMBOBOX"),
            "",
            CBS_DROPDOWNLIST | WS_VSCROLL | WS_TABSTOP,
            0,
            x,
            y,
            w,
            h,
            id,
        );
        // Drop-down height includes the list; the closed height follows the font automatically.
        let _ = h;
        hwnd
    }

    pub fn tab(&self, parent: HWND, x: i32, y: i32, w: i32, h: i32, id: usize) -> HWND {
        let hwnd = self.place(parent, windows::core::w!("SysTabControl32"), "", WS_TABSTOP, 0, x, y, w, h, id);
        set_font(hwnd, self.fonts.ui);
        hwnd
    }

    pub fn hwnd_inst() -> windows::Win32::Foundation::HINSTANCE {
        hinst()
    }
}
