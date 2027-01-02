//! Modal dialogs: Add Download, Properties, About, Delete confirmation and custom speed limit.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use base64::Engine;
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetSysColorBrush, COLOR_BTNFACE};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Controls::{
    TCIF_TEXT, TCITEMW, TCM_GETCURSEL, TCM_INSERTITEMW, TCN_SELCHANGE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::aria2::{initial_name, TaskOptions};
use crate::i18n::{t, tf};
use crate::settings::Settings;
use crate::shell;
use crate::task::{
    build_checksum, format_size, format_speed, format_unix_time, parse_source, validate_range,
    Category, SourceKind, Task, TaskStatus, ALL_CATEGORIES,
};
use crate::ui::theme::s;
use crate::ui::widgets::*;
use crate::util::wide;

pub const ID_OK: usize = 1;
pub const ID_CANCEL: usize = 2;
pub const ID_APPLY: usize = 3;

const BN_CLICKED_I: u32 = 0;
const EN_CHANGE_I: u32 = 0x0300;

fn cmd_id(wp: WPARAM) -> usize {
    (wp.0 & 0xFFFF) as usize
}
fn cmd_code(wp: WPARAM) -> u32 {
    ((wp.0 >> 16) & 0xFFFF) as u32
}
fn ctrl_hwnd(lp: LPARAM) -> HWND {
    HWND(lp.0 as *mut c_void)
}

/// Standard modal message loop: `IsDialogMessageW` gives Tab/Enter/Esc keyboard navigation.
pub fn modal_loop(dlg: HWND) {
    unsafe {
        let mut msg = MSG::default();
        while IsWindow(Some(dlg)).as_bool() {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            if !IsDialogMessageW(dlg, &msg).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

fn begin_modal(dlg: HWND, owner: HWND) {
    unsafe {
        if !owner.0.is_null() {
            let _ = EnableWindow(owner, false);
        }
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetForegroundWindow(dlg);
    }
}

fn end_modal(owner: HWND) {
    unsafe {
        if !owner.0.is_null() {
            let _ = EnableWindow(owner, true);
            let _ = SetForegroundWindow(owner);
        }
    }
}

pub fn msg_error(owner: HWND, text: &str) {
    let a = wide(text);
    let c = wide("DL8");
    unsafe {
        MessageBoxW(Some(owner), PCWSTR(a.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONWARNING);
    }
}

pub fn msg_info(owner: HWND, text: &str) {
    let a = wide(text);
    let c = wide("DL8");
    unsafe {
        MessageBoxW(Some(owner), PCWSTR(a.as_ptr()), PCWSTR(c.as_ptr()), MB_OK | MB_ICONINFORMATION);
    }
}

/// Yes/No confirmation; returns true for Yes.
pub fn msg_confirm(owner: HWND, text: &str) -> bool {
    let a = wide(text);
    let c = wide("DL8");
    let r = unsafe {
        MessageBoxW(Some(owner), PCWSTR(a.as_ptr()), PCWSTR(c.as_ptr()), MB_YESNO | MB_ICONQUESTION)
    };
    r == IDYES
}

// ===========================================================================
// Add Download dialog
// ===========================================================================

const ADD_TAB: usize = 240;
const ADD_URL: usize = 201;
const ADD_PASTE: usize = 202;
const ADD_CLEAR: usize = 203;
const ADD_DIR: usize = 204;
const ADD_BROWSE: usize = 205;
const ADD_OUT: usize = 206;
const ADD_CAT: usize = 207;
const ADD_SPLIT: usize = 208;
const ADD_CONN: usize = 209;
const ADD_START: usize = 210;
const ADD_REFERER: usize = 220;
const ADD_UA: usize = 221;
const ADD_COOKIE: usize = 222;
const ADD_USER: usize = 223;
const ADD_PASS: usize = 224;
const ADD_LIMIT: usize = 225;
const ADD_CHECK_ALGO: usize = 226;
const ADD_CHECK_VAL: usize = 227;
const ADD_MIRRORS: usize = 230;

const ADD_W: i32 = 660;
const ADD_H: i32 = 524;

#[derive(Clone, Debug)]
pub struct AddDraft {
    pub kind: SourceKind,
    pub urls: Vec<String>,
    pub source_b64: String,
    pub source_file: String,
    pub dir: String,
    pub out: String,
    pub name: String,
    pub category: Option<Category>,
    pub options: TaskOptions,
}

#[derive(Clone, Debug, Default)]
pub struct AddDialogResult {
    pub drafts: Vec<AddDraft>,
    pub start: bool,
}

pub struct AddDlg {
    ui: DialogUi,
    owner: HWND,
    hwnd: HWND,
    page: usize,
    pages: [Vec<HWND>; 3],
    url: HWND,
    dir: HWND,
    out: HWND,
    cat: HWND,
    split: HWND,
    conn: HWND,
    start: HWND,
    referer: HWND,
    ua: HWND,
    cookie: HWND,
    user: HWND,
    pass: HWND,
    limit: HWND,
    check_algo: HWND,
    check_val: HWND,
    mirrors: HWND,
    ok: HWND,
    result: Option<AddDialogResult>,
}

pub fn show_add_download(owner: HWND, dpi: u32, _settings: &Settings, initial_urls: &str) -> Option<AddDialogResult> {
    let mut st = Box::new(AddDlg {
        ui: DialogUi::new(dpi),
        owner,
        hwnd: HWND::default(),
        page: 0,
        pages: [Vec::new(), Vec::new(), Vec::new()],
        url: HWND::default(),
        dir: HWND::default(),
        out: HWND::default(),
        cat: HWND::default(),
        split: HWND::default(),
        conn: HWND::default(),
        start: HWND::default(),
        referer: HWND::default(),
        ua: HWND::default(),
        cookie: HWND::default(),
        user: HWND::default(),
        pass: HWND::default(),
        limit: HWND::default(),
        check_algo: HWND::default(),
        check_val: HWND::default(),
        mirrors: HWND::default(),
        ok: HWND::default(),
        result: None,
    });
    let dlg = match st.ui.create_popup(
        w!("Dl8AddDlg"),
        t("新增下載"),
        ADD_W,
        ADD_H,
        owner,
        0,
        0,
        &*st as *const AddDlg as *const c_void,
    ) {
        Some(h) => h,
        None => return None,
    };
    st.hwnd = dlg;
    build_add_controls(&mut st);
    // Prefill from caller (clipboard / drag-drop / command line).
    if !initial_urls.trim().is_empty() {
        set_text(st.url, initial_urls.trim());
    }
    begin_modal(dlg, owner);
    unsafe {
        let _ = SetFocus(Some(st.url));
    }
    modal_loop(dlg);
    end_modal(owner);
    st.result.take()
}

fn tab_add(ui: &DialogUi, tab: HWND, idx: usize, text: &str) {
    let w = crate::util::wide(text);
    let item = TCITEMW {
        mask: TCIF_TEXT,
        pszText: PWSTR(w.as_ptr() as *mut u16),
        cchTextMax: w.len() as i32,
        ..Default::default()
    };
    unsafe {
        let _ = SendMessageW(
            tab,
            TCM_INSERTITEMW,
            Some(WPARAM(idx)),
            Some(LPARAM(&item as *const TCITEMW as isize)),
        );
    }
    let _ = ui;
}

fn build_add_controls(st: &mut AddDlg) {
    let dlg = st.hwnd;
    // Coordinates below are written with DialogUi (which scales logical -> physical).
    let ui = &st.ui;

    // ---- tab control ----
    let tab = ui.tab(dlg, 12, 12, ADD_W - 24, ADD_H - 70, ADD_TAB);
    tab_add(ui, tab, 0, t("基本"));
    tab_add(ui, tab, 1, t("進階"));
    tab_add(ui, tab, 2, t("鏡像"));
    ui.adopt_tab_background(tab);

    // ---- Basic page ----
    let mut p0: Vec<HWND> = Vec::new();
    p0.push(ui.label_gray(dlg, t("網址（一行一個；支援 http://、https://、ftp://、magnet:? 或本機 .torrent／.metalink 路徑）"), 28, 44, 594, 18));
    st.url = ui.edit(dlg, "", 28, 64, 486, 114, ADD_URL, true, false);
    p0.push(st.url);
    p0.push(ui.button(dlg, t("從剪貼簿貼上"), 522, 64, 102, 28, ADD_PASTE, false));
    p0.push(ui.button(dlg, t("清除"), 522, 98, 102, 28, ADD_CLEAR, false));
    p0.push(ui.label(dlg, t("儲存資料夾"), 28, 190, 80, 20));
    st.dir = ui.edit(dlg, &crate::settings::Settings::default().default_dir, 112, 186, 402, 26, ADD_DIR, false, false);
    // Prefill with the user's configured folder (caller's settings).
    let def_dir = crate::app::with_app(st.owner, |app| app.settings.default_dir.clone()).unwrap_or_default();
    set_text(st.dir, &def_dir);
    p0.push(st.dir);
    p0.push(ui.button(dlg, t("瀏覽…"), 522, 185, 102, 28, ADD_BROWSE, false));
    p0.push(ui.label(dlg, t("另存檔名（選填）"), 28, 226, 110, 20));
    st.out = ui.edit(dlg, "", 140, 222, 200, 26, ADD_OUT, false, false);
    p0.push(st.out);
    p0.push(ui.label(dlg, t("分類"), 360, 226, 40, 20));
    st.cat = ui.combo(dlg, 402, 221, 220, 220, ADD_CAT);
    combo_add(st.cat, t("自動"));
    for c in ALL_CATEGORIES {
        combo_add(st.cat, &c.label());
    }
    combo_set_sel(st.cat, 0);
    p0.push(st.cat);
    p0.push(ui.label(dlg, t("分割數"), 28, 262, 60, 20));
    let def_split = crate::app::with_app(st.owner, |app| app.settings.default_split).unwrap_or(4);
    let def_conn = crate::app::with_app(st.owner, |app| app.settings.max_conn_per_server).unwrap_or(4);
    st.split = ui.edit(dlg, &def_split.to_string(), 112, 258, 56, 26, ADD_SPLIT, false, false);
    p0.push(st.split);
    p0.push(ui.label(dlg, t("每伺服器連線數"), 196, 262, 110, 20));
    st.conn = ui.edit(dlg, &def_conn.to_string(), 312, 258, 56, 26, ADD_CONN, false, false);
    p0.push(st.conn);
    st.start = ui.checkbox(dlg, t("開始下載"), 28, 300, 220, 22, ADD_START);
    set_checked(st.start, true);
    p0.push(st.start);
    p0.push(ui.label_gray(dlg, t("magnet 與 .torrent 會先取得中繼資料再開始下載；分類選擇「自動」時會依副檔名自動判斷。"), 28, 334, 594, 36));
    p0.push(ui.label_gray(dlg, t("URL 為空時無法確定；驗證失敗會顯示訊息。"), 28, 384, 594, 18));
    st.pages[0] = p0;

    // ---- Advanced page ----
    let mut p1: Vec<HWND> = Vec::new();
    p1.push(ui.label(dlg, "Referer", 28, 48, 100, 20));
    st.referer = ui.edit(dlg, "", 140, 44, 482, 26, ADD_REFERER, false, false);
    p1.push(st.referer);
    p1.push(ui.label(dlg, "User-Agent", 28, 82, 100, 20));
    st.ua = ui.edit(dlg, "", 140, 78, 482, 26, ADD_UA, false, false);
    p1.push(st.ua);
    p1.push(ui.label(dlg, "Cookie", 28, 116, 100, 20));
    st.cookie = ui.edit(dlg, "", 140, 112, 482, 56, ADD_COOKIE, true, false);
    p1.push(st.cookie);
    p1.push(ui.label(dlg, t("HTTP 使用者"), 28, 184, 100, 20));
    st.user = ui.edit(dlg, "", 140, 180, 160, 26, ADD_USER, false, false);
    p1.push(st.user);
    p1.push(ui.label(dlg, t("密碼"), 316, 184, 44, 20));
    st.pass = ui.edit(dlg, "", 364, 180, 258, 26, ADD_PASS, false, false);
    p1.push(st.pass);
    p1.push(ui.label(dlg, t("速度限制"), 28, 218, 100, 20));
    st.limit = ui.edit(dlg, "0", 140, 214, 80, 26, ADD_LIMIT, false, false);
    p1.push(st.limit);
    p1.push(ui.label_gray(dlg, t("KB/s（0 = 不限）"), 228, 218, 200, 20));
    p1.push(ui.group(dlg, t("校驗"), 28, 252, 594, 94));
    p1.push(ui.label(dlg, t("類型"), 44, 283, 50, 20));
    st.check_algo = ui.combo(dlg, 100, 278, 140, 160, ADD_CHECK_ALGO);
    combo_add(st.check_algo, t("無"));
    combo_add(st.check_algo, "SHA-256");
    combo_add(st.check_algo, "SHA-1");
    combo_add(st.check_algo, "MD5");
    combo_set_sel(st.check_algo, 0);
    p1.push(st.check_algo);
    p1.push(ui.label(dlg, t("校驗值"), 256, 283, 60, 20));
    st.check_val = ui.edit(dlg, "", 322, 278, 286, 26, ADD_CHECK_VAL, false, false);
    p1.push(st.check_val);
    p1.push(ui.label_gray(dlg, t("十六進位字串：SHA-256 64 碼、SHA-1 40 碼、MD5 32 碼（選填）"), 44, 316, 560, 20));
    p1.push(ui.label_gray(dlg, t("進階選項為選填；留空時使用 aria2 預設值。"), 28, 364, 594, 20));
    st.pages[1] = p1;

    // ---- Mirrors page ----
    let mut p2: Vec<HWND> = Vec::new();
    p2.push(ui.label(dlg, t("鏡像網址（一行一個，選填）"), 28, 48, 300, 20));
    st.mirrors = ui.edit(dlg, "", 28, 72, 594, 200, ADD_MIRRORS, true, false);
    p2.push(st.mirrors);
    p2.push(ui.label_gray(dlg, t("鏡像會與主網址一起交給 aria2 作為備用來源；僅套用於 http／https／ftp 網址。"), 28, 282, 594, 36));
    st.pages[2] = p2;

    // ---- Footer ----
    st.ok = ui.button(dlg, t("確定"), ADD_W - 216, ADD_H - 44, 96, 30, ID_OK, true);
    let _ = ui.button(dlg, t("取消"), ADD_W - 110, ADD_H - 44, 96, 30, ID_CANCEL, false);

    show_add_page(st, 0);
}

fn show_add_page(st: &mut AddDlg, page: usize) {
    st.page = page;
    for (i, list) in st.pages.iter().enumerate() {
        for &h in list {
            if !h.0.is_null() {
                unsafe {
                    let _ = ShowWindow(h, if i == page { SW_SHOW } else { SW_HIDE });
                }
            }
        }
    }
}

fn add_update_ok(st: &AddDlg) {
    let empty = get_text(st.url).trim().is_empty();
    enable(st.ok, !empty);
}

fn add_collect(st: &AddDlg) -> Result<AddDialogResult, String> {
    let url_text = get_text(st.url);
    let sources = crate::task::parse_source_lines(&url_text)?;
    let dir = get_text(st.dir).trim().to_string();
    if dir.is_empty() {
        return Err(t("請選擇儲存資料夾。").to_string());
    }
    let out = get_text(st.out).trim().to_string();
    if out.chars().any(|c| matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return Err(t("檔名含有無效字元。").to_string());
    }
    let split = validate_range(&get_text(st.split), 1, 16, t("分割數"))? as u32;
    let conn = validate_range(&get_text(st.conn), 1, 16, t("每伺服器連線數"))? as u32;
    let limit_kb = validate_range(&get_text(st.limit), 0, 1_000_000, t("速度限制"))? as u64;
    let algo = match combo_sel(st.check_algo).unwrap_or(0) {
        1 => "sha-256",
        2 => "sha-1",
        3 => "md5",
        _ => "",
    };
    let checksum = build_checksum(algo, &get_text(st.check_val))?;
    let mut mirrors: Vec<String> = Vec::new();
    for line in get_text(st.mirrors).lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match parse_source(line) {
            Ok(p) if p.kind == SourceKind::Uri => mirrors.push(p.value),
            _ => return Err(tf("鏡像網址無效：{}", &[line])),
        }
    }
    let category = match combo_sel(st.cat).unwrap_or(0) {
        0 => None,
        i => Some(Category::from_code((i - 1) as u8)),
    };
    let cookie_text = get_text(st.cookie);
    let mut headers: Vec<String> = Vec::new();
    for line in cookie_text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.to_ascii_lowercase().starts_with("cookie:") {
            headers.push(line.to_string());
        } else {
            headers.push(format!("Cookie: {line}"));
        }
    }
    let options = TaskOptions {
        split: Some(split),
        max_conn: Some(conn),
        referer: get_text(st.referer).trim().to_string(),
        user_agent: get_text(st.ua).trim().to_string(),
        headers,
        http_user: get_text(st.user),
        http_passwd: get_text(st.pass),
        max_download_limit: limit_kb * 1024,
        checksum,
        ..Default::default()
    };
    let mut drafts: Vec<AddDraft> = Vec::new();
    for src in sources {
        match src.kind {
            SourceKind::Uri => {
                let mut urls = vec![src.value.clone()];
                urls.extend(mirrors.iter().cloned());
                drafts.push(AddDraft {
                    kind: SourceKind::Uri,
                    urls,
                    source_b64: String::new(),
                    source_file: String::new(),
                    dir: dir.clone(),
                    out: out.clone(),
                    name: initial_name(&src.value),
                    category,
                    options: options.clone(),
                });
            }
            SourceKind::Magnet => drafts.push(AddDraft {
                kind: SourceKind::Magnet,
                urls: vec![src.value.clone()],
                source_b64: String::new(),
                source_file: String::new(),
                dir: dir.clone(),
                out: String::new(),
                name: initial_name(&src.value),
                category,
                options: options.clone(),
            }),
            SourceKind::Torrent | SourceKind::Metalink => {
                let bytes = std::fs::read(&src.value)
                    .map_err(|e| tf("無法讀取檔案：{}", &[&format!("{} ({})", src.value, e)]))?;
                let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                let placeholder = if src.kind == SourceKind::Torrent {
                    t("Torrent 檔案").to_string()
                } else {
                    t("Metalink 檔案").to_string()
                };
                drafts.push(AddDraft {
                    kind: src.kind,
                    urls: Vec::new(),
                    source_b64: b64,
                    source_file: src.value.clone(),
                    dir: dir.clone(),
                    out: String::new(),
                    name: placeholder,
                    category,
                    options: options.clone(),
                });
            }
        }
    }
    Ok(AddDialogResult {
        drafts,
        start: checked(st.start),
    })
}

unsafe extern "system" fn add_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AddDlg;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;
        match msg {
            WM_COMMAND => {
                let id = cmd_id(wparam);
                let code = cmd_code(wparam);
                if id == ADD_TAB as usize && code == (TCN_SELCHANGE as u32) {
                    // TCN_SELCHANGE arrives via WM_NOTIFY, handled below.
                }
                if code == BN_CLICKED_I || code == EN_CHANGE_I || code == 1 {
                    match id {
                        ID_OK => {
                            if code == BN_CLICKED_I || code == 1 {
                                match add_collect(st) {
                                    Ok(res) => {
                                        st.result = Some(res);
                                        let _ = DestroyWindow(hwnd);
                                    }
                                    Err(e) => msg_error(hwnd, &e),
                                }
                            }
                        }
                        ID_CANCEL => {
                            let _ = DestroyWindow(hwnd);
                        }
                        ADD_PASTE => {
                            if let Some(txt) = shell::get_clipboard_text(hwnd) {
                                let cur = get_text(st.url);
                                let joined = if cur.trim().is_empty() {
                                    txt.trim().to_string()
                                } else {
                                    format!("{}\r\n{}", cur.trim_end(), txt.trim())
                                };
                                set_text(st.url, &joined);
                            }
                        }
                        ADD_CLEAR => set_text(st.url, ""),
                        ADD_BROWSE => {
                            let cur = get_text(st.dir);
                            let start = if cur.trim().is_empty() { None } else { Some(std::path::Path::new(cur.trim())) };
                            if let Some(p) = shell::pick_folder(hwnd, t("選擇儲存資料夾"), start) {
                                set_text(st.dir, &p.to_string_lossy());
                            }
                        }
                        ADD_URL => {
                            if code == EN_CHANGE_I {
                                add_update_ok(st);
                            }
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_NOTIFY => {
                let nm = &*(lparam.0 as *const windows::Win32::UI::Controls::NMHDR);
                if nm.idFrom == ADD_TAB && nm.code == TCN_SELCHANGE {
                    let sel = SendMessageW(nm.hwndFrom, TCM_GETCURSEL, None, None).0 as usize;
                    if sel < 3 {
                        show_add_page(st, sel);
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CTLCOLOREDIT => st.ui.ctlcolor(wparam, lparam, true),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// ===========================================================================
// Delete confirmation dialog
// ===========================================================================

const DEL_ERASE: usize = 301;
const DEL_TEXT: usize = 302;

struct DelDlg {
    ui: DialogUi,
    erase: HWND,
    result: Option<bool>,
}

/// Ask before deleting tasks. Returns `Some(also_delete_files)` or `None` when cancelled.
pub fn show_delete_confirm(owner: HWND, dpi: u32, count: usize) -> Option<bool> {
    let mut st = Box::new(DelDlg {
        ui: DialogUi::new(dpi),
        erase: HWND::default(),
        result: None,
    });
    let dlg = st.ui.create_popup(
        w!("Dl8DelDlg"),
        t("刪除"),
        440,
        170,
        owner,
        0,
        0,
        &*st as *const DelDlg as *const c_void,
    )?;
    let ui = &st.ui;
    let text = tf("確定要刪除選取的 {} 個任務嗎？", &[&count.to_string()]);
    let lbl = ui.label_wrap(dlg, &text, 20, 16, 400, 36);
    let _ = lbl;
    let _ = DEL_TEXT;
    st.erase = ui.checkbox(dlg, t("同時刪除已下載／未完成的檔案與 .aria2 控制檔"), 20, 58, 400, 22, DEL_ERASE);
    set_checked(st.erase, false);
    let _ = ui.button(dlg, t("確定"), 216, 118, 96, 30, ID_OK, true);
    let _ = ui.button(dlg, t("取消"), 320, 118, 96, 30, ID_CANCEL, false);
    begin_modal(dlg, owner);
    modal_loop(dlg);
    end_modal(owner);
    st.result.take()
}

unsafe extern "system" fn del_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DelDlg;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;
        match msg {
            WM_COMMAND => {
                let id = cmd_id(wparam);
                let code = cmd_code(wparam);
                if code == BN_CLICKED_I || code == 1 {
                    match id {
                        ID_OK => {
                            st.result = Some(checked(st.erase));
                            let _ = DestroyWindow(hwnd);
                        }
                        ID_CANCEL => {
                            let _ = DestroyWindow(hwnd);
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// ===========================================================================
// Custom speed limit dialog
// ===========================================================================

const LIMIT_EDIT: usize = 311;

struct LimitDlg {
    ui: DialogUi,
    edit: HWND,
    result: Option<u32>,
}

/// Prompt for a custom global speed limit in KB/s (0 = unlimited).
pub fn show_speed_limit(owner: HWND, dpi: u32, current_kb: u32) -> Option<u32> {
    let mut st = Box::new(LimitDlg {
        ui: DialogUi::new(dpi),
        edit: HWND::default(),
        result: None,
    });
    let dlg = st.ui.create_popup(
        w!("Dl8LimitDlg"),
        t("自訂速度限制"),
        360,
        150,
        owner,
        0,
        0,
        &*st as *const LimitDlg as *const c_void,
    )?;
    let ui = &st.ui;
    let _ = ui.label(dlg, t("全域下載速度限制（KB/s，0 = 不限）："), 18, 18, 420, 20);
    let init = if current_kb > 0 { current_kb.to_string() } else { String::new() };
    st.edit = ui.edit(dlg, &init, 18, 46, 140, 26, LIMIT_EDIT, false, false);
    let _ = ui.label_gray(dlg, t("例如 512 = 512 KB/s"), 168, 50, 170, 20);
    let _ = ui.button(dlg, t("確定"), 144, 100, 96, 30, ID_OK, true);
    let _ = ui.button(dlg, t("取消"), 248, 100, 96, 30, ID_CANCEL, false);
    begin_modal(dlg, owner);
    unsafe {
        let _ = SetFocus(Some(st.edit));
    }
    modal_loop(dlg);
    end_modal(owner);
    st.result.take()
}

unsafe extern "system" fn limit_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut LimitDlg;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;
        match msg {
            WM_COMMAND => {
                let id = cmd_id(wparam);
                let code = cmd_code(wparam);
                if code == BN_CLICKED_I || code == 1 {
                    match id {
                        ID_OK => match validate_range(&get_text(st.edit), 0, 1_000_000, t("速度限制")) {
                            Ok(v) => {
                                st.result = Some(v as u32);
                                let _ = DestroyWindow(hwnd);
                            }
                            Err(e) => msg_error(hwnd, &e),
                        },
                        ID_CANCEL => {
                            let _ = DestroyWindow(hwnd);
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// ===========================================================================
// About dialog
// ===========================================================================

struct AboutDlg {
    ui: DialogUi,
}

pub fn show_about(owner: HWND, dpi: u32) {
    let st = Box::new(AboutDlg {
        ui: DialogUi::new(dpi),
    });
    let Some(dlg) = st.ui.create_popup(
        w!("Dl8AboutDlg"),
        t("關於 DL8"),
        480,
        352,
        owner,
        0,
        0,
        &*st as *const AboutDlg as *const c_void,
    ) else {
        return;
    };
    let ui = &st.ui;
    // App icon on the left.
    let icon = crate::ui::icons::load_icon(crate::ui::widgets::hinst(), crate::ui::icons::ResIcon::App, s(dpi, 56), s(dpi, 56));
    let icon_static = create_window(
        0,
        w!("STATIC"),
        "",
        crate::ui::widgets::WS_CHILD | crate::ui::widgets::WS_VISIBLE | 0x0003, /* SS_ICON */
        s(dpi, 22),
        s(dpi, 20),
        s(dpi, 60),
        s(dpi, 60),
        Some(dlg),
        0,
        None,
    );
    if let (Some(h), Some(hic)) = (icon_static, icon) {
        unsafe {
            SendMessageW(
                h,
                0x0170, /* STM_SETICON */
                Some(WPARAM(hic.0 as usize)),
                Some(LPARAM(0)),
            );
        }
    }
    // Title + version block.
    let title = ui.label(dlg, "DL8", 96, 20, 360, 28);
    set_font(title, ui.fonts.large_bold);
    let _ = ui.label(dlg, &tf("版本 {}", &[env!("CARGO_PKG_VERSION")]), 98, 50, 360, 18);
    let aria2_ver = crate::app::with_app(owner, |app| {
        if app.aria2_version.is_empty() {
            t("未知（aria2 未連線）").to_string()
        } else {
            app.aria2_version.clone()
        }
    })
    .unwrap_or_else(|| t("未知").to_string());
    let _ = ui.label(dlg, &tf("aria2 版本：{}", &[&aria2_ver]), 98, 70, 360, 18);
    let _ = ui.label(dlg, &tf("建置時間：{}", &[crate::BUILD_DATETIME]), 98, 90, 360, 18);

    let _ = ui.group(dlg, t("專案說明"), 18, 122, 444, 166);
    let desc = t("DL8 是使用 Rust 與原生 Win32 GUI 撰寫的 Windows 下載管理員：左側分類樹、右側下載清單、工具列、詳細資訊面板與懸浮窗。下載引擎採用 aria2（JSON-RPC），支援 HTTP／HTTPS／FTP、magnet 與 torrent。");
    let _ = ui.label_wrap(dlg, desc, 30, 142, 420, 62);
    let _ = ui.label(dlg, t("專案：https://github.com/abbychau/DL8"), 30, 208, 420, 18);
    let _ = ui.label(dlg, t("網站：https://abbychau.github.io/DL8/"), 30, 228, 420, 18);
    let _ = ui.label_gray(dlg, t("授權：MIT License　｜　下載引擎：aria2 1.37.0（GPLv2+，https://aria2.github.io/）"), 30, 254, 424, 20);
    let _ = ui.button(dlg, t("確定"), 366, 304, 96, 30, ID_OK, true);
    begin_modal(dlg, owner);
    modal_loop(dlg);
    end_modal(owner);
    if let Some(hic) = icon {
        unsafe {
            let _ = DestroyIcon(hic);
        }
    }
}

unsafe extern "system" fn about_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AboutDlg;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;
        match msg {
            WM_COMMAND => {
                let id = cmd_id(wparam);
                let code = cmd_code(wparam);
                if id == ID_OK && (code == BN_CLICKED_I || code == 1) {
                    let _ = DestroyWindow(hwnd);
                } else if id == ID_CANCEL {
                    let _ = DestroyWindow(hwnd);
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// ===========================================================================
// Properties dialog
// ===========================================================================

const PROP_LIMIT: usize = 401;
const PROP_SPLIT: usize = 402;
const PROP_CONN: usize = 403;
const PROP_COPY_NAME: usize = 410;
const PROP_COPY_URL: usize = 411;
const PROP_COPY_PATH: usize = 412;
const PROP_COPY_GID: usize = 413;

#[derive(Clone, Debug, Default)]
pub struct PropsResult {
    pub limit_kb: u64,
    pub split: u32,
    pub conn: u32,
}

struct PropsDlg {
    ui: DialogUi,
    limit: HWND,
    split: HWND,
    conn: HWND,
    editable: bool,
    /// Values behind the copy buttons: file name, URL, native path, GID.
    copy_values: [String; 4],
    result: Option<PropsResult>,
}

/// Show the properties dialog for a task. `editable` enables the aria2.changeOption fields.
pub fn show_properties(owner: HWND, dpi: u32, task: &Task, now: i64) -> Option<PropsResult> {
    let editable = !matches!(task.status, TaskStatus::Complete | TaskStatus::Removed);
    let mut st = Box::new(PropsDlg {
        ui: DialogUi::new(dpi),
        limit: HWND::default(),
        split: HWND::default(),
        conn: HWND::default(),
        editable,
        copy_values: std::array::from_fn(|_| String::new()),
        result: None,
    });
    let dlg = st.ui.create_popup(
        w!("Dl8PropsDlg"),
        t("內容"),
        656,
        632,
        owner,
        0,
        0,
        &*st as *const PropsDlg as *const c_void,
    )?;
    let ui = &st.ui;
    let _ = ui.group(dlg, t("任務資訊"), 14, 10, 628, 408);
    let url = task.urls.first().cloned().unwrap_or_default();
    let native_path = task.effective_path().replace('/', "\\");
    st.copy_values = [task.name.clone(), url.clone(), native_path, task.gid.clone()];
    let error = task.error_text();
    let info: Vec<(&str, String)> = vec![
        (t("檔名"), task.name.clone()),
        (t("網址"), url),
        (t("儲存路徑"), task.effective_path()),
        (t("大小"), format_size(task.total_length)),
        (t("已完成"), format!("{} ({:.1}%)", format_size(task.completed_length), task.progress() * 100.0)),
        (t("進度"), format!("{:.1}%", task.progress() * 100.0)),
        (t("速度"), format_speed(task.speed)),
        (t("平均速度"), format_speed(task.average_speed(now))),
        (t("連線數"), task.connections.to_string()),
        (t("分片數"), format!("{}（每片 {}）", task.num_pieces, format_size(task.piece_length))),
        (t("狀態"), task.status_text()),
        (t("分類"), task.category().label()),
        (t("GID"), task.gid.clone()),
        (t("建立時間"), format_unix_time(task.added_at)),
        (t("完成時間"), format_unix_time(task.completed_at)),
        (t("錯誤訊息"), if error.is_empty() { "—".to_string() } else { error }),
    ];
    // Leave a 2 logical px gap between rows (previously the 22 px edits stepped by 21 px and
    // overlapped, which made the hover highlight flicker).
    for (i, (k, v)) in info.iter().enumerate() {
        let ey = 30 + i as i32 * 24;
        let _ = ui.label_gray(dlg, k, 28, ey + 2, 80, 18);
        let copy = match i {
            0 => Some((PROP_COPY_NAME, 0usize)),
            1 => Some((PROP_COPY_URL, 1usize)),
            2 => Some((PROP_COPY_PATH, 2usize)),
            12 => Some((PROP_COPY_GID, 3usize)),
            _ => None,
        };
        let edit_w = if copy.is_some() { 454 } else { 516 };
        let val = ui.edit(dlg, v, 112, ey, edit_w, 22, 0, false, true);
        set_font(val, ui.fonts.ui);
        if let Some((id, _)) = copy {
            let _ = ui.button(dlg, t("複製"), 574, ey - 1, 54, 24, id, false);
        }
    }

    let _ = ui.group(dlg, t("下載選項（以 aria2.changeOption 即時套用）"), 14, 428, 628, 132);
    let _ = ui.label(dlg, t("速度限制"), 28, 460, 100, 20);
    let lim_kb = task.options.max_download_limit / 1024;
    st.limit = ui.edit(dlg, &lim_kb.to_string(), 150, 456, 90, 26, PROP_LIMIT, false, false);
    let _ = ui.label_gray(dlg, t("KB/s（0 = 不限）"), 250, 460, 180, 20);
    let _ = ui.label(dlg, t("分割數"), 28, 494, 100, 20);
    st.split = ui.edit(dlg, &task.options.split.unwrap_or(4).to_string(), 150, 490, 60, 26, PROP_SPLIT, false, false);
    let _ = ui.label_gray(dlg, t("（1–16）"), 220, 494, 80, 20);
    let _ = ui.label(dlg, t("每伺服器連線數"), 28, 528, 110, 20);
    st.conn = ui.edit(dlg, &task.options.max_conn.unwrap_or(4).to_string(), 150, 524, 60, 26, PROP_CONN, false, false);
    let _ = ui.label_gray(dlg, t("（1–16）"), 220, 528, 80, 20);
    if editable {
        let _ = ui.label_gray(dlg, t("修改後按「確定」立即套用；已完成或已移除的任務無法修改。"), 300, 494, 330, 40);
    } else {
        let _ = ui.label_gray(dlg, t("已完成的任務無法修改下載選項。"), 300, 494, 330, 40);
        enable(st.limit, false);
        enable(st.split, false);
        enable(st.conn, false);
    }
    let _ = ui.button(dlg, t("確定"), 432, 584, 96, 30, ID_OK, true);
    let _ = ui.button(dlg, t("取消"), 536, 584, 96, 30, ID_CANCEL, false);
    begin_modal(dlg, owner);
    modal_loop(dlg);
    end_modal(owner);
    st.result.take()
}

unsafe extern "system" fn props_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PropsDlg;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;
        match msg {
            WM_COMMAND => {
                let id = cmd_id(wparam);
                let code = cmd_code(wparam);
                if code == BN_CLICKED_I || code == 1 {
                    match id {
                        ID_OK => {
                            if !st.editable {
                                let _ = DestroyWindow(hwnd);
                                return LRESULT(0);
                            }
                            let res = (|| -> Result<PropsResult, String> {
                                let limit = validate_range(&get_text(st.limit), 0, 1_000_000, t("速度限制"))? as u64;
                                let split = validate_range(&get_text(st.split), 1, 16, t("分割數"))? as u32;
                                let conn = validate_range(&get_text(st.conn), 1, 16, t("每伺服器連線數"))? as u32;
                                Ok(PropsResult { limit_kb: limit, split, conn })
                            })();
                            match res {
                                Ok(r) => {
                                    st.result = Some(r);
                                    let _ = DestroyWindow(hwnd);
                                }
                                Err(e) => msg_error(hwnd, &e),
                            }
                        }
                        ID_CANCEL => {
                            let _ = DestroyWindow(hwnd);
                        }
                        PROP_COPY_NAME | PROP_COPY_URL | PROP_COPY_PATH | PROP_COPY_GID => {
                            let idx = match id {
                                PROP_COPY_NAME => 0,
                                PROP_COPY_URL => 1,
                                PROP_COPY_PATH => 2,
                                _ => 3,
                            };
                            let text = st.copy_values[idx].clone();
                            if !text.is_empty() {
                                let _ = crate::shell::set_clipboard_text(hwnd, &text);
                            }
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CTLCOLOREDIT => st.ui.ctlcolor(wparam, lparam, true),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// ===========================================================================
// Read-only text viewer (aria2 log)
// ===========================================================================

struct TextDlg {
    ui: DialogUi,
    edit: HWND,
}

pub fn show_text_viewer(owner: HWND, dpi: u32, title: &str, text: &str, open_path: &Path) {
    let st = Box::new(TextDlg {
        ui: DialogUi::new(dpi),
        edit: HWND::default(),
    });
    let Some(dlg) = st.ui.create_popup(
        w!("Dl8TextDlg"),
        title,
        780,
        500,
        owner,
        0,
        0,
        &*st as *const TextDlg as *const c_void,
    ) else {
        return;
    };
    let ui = &st.ui;
    let _ = ui.label_gray(dlg, &open_path.to_string_lossy(), 16, 10, 748, 18);
    let edit = ui.edit(dlg, text, 16, 32, 748, 408, 0, true, true);
    set_font(edit, ui.fonts.mono);
    unsafe {
        let _ = SendMessageW(edit, EM_SETSEL_W, Some(WPARAM(0)), Some(LPARAM(0)));
    }
    let _ = ui.button(dlg, t("開啟日誌資料夾"), 16, 452, 140, 30, 11, false);
    let _ = ui.button(dlg, t("關閉"), 668, 452, 96, 30, ID_OK, true);
    begin_modal(dlg, owner);
    modal_loop(dlg);
    end_modal(owner);
}

unsafe extern "system" fn text_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TextDlg;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &mut *ptr;
        match msg {
            WM_COMMAND => {
                let id = cmd_id(wparam);
                let code = cmd_code(wparam);
                if code == BN_CLICKED_I || code == 1 {
                    if id == ID_OK || id == ID_CANCEL {
                        let _ = DestroyWindow(hwnd);
                    } else if id == 11 {
                        let _ = shell::reveal_in_explorer(hwnd, &crate::task::data_dir());
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CTLCOLOREDIT => st.ui.ctlcolor(wparam, lparam, true),
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Register all dialog window classes. Call once at startup.
pub fn register_classes(hinst: windows::Win32::Foundation::HINSTANCE) {
    let defs: [(&str, WNDPROC); 6] = [
        ("Dl8AddDlg", Some(add_wndproc)),
        ("Dl8DelDlg", Some(del_wndproc)),
        ("Dl8LimitDlg", Some(limit_wndproc)),
        ("Dl8AboutDlg", Some(about_wndproc)),
        ("Dl8PropsDlg", Some(props_wndproc)),
        ("Dl8TextDlg", Some(text_wndproc)),
    ];
    for (name, proc_) in defs {
        let wname = wide(name);
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: proc_,
            hInstance: hinst,
            hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
            hbrBackground: unsafe { GetSysColorBrush(COLOR_BTNFACE) },
            lpszClassName: PCWSTR(wname.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassExW(&wc);
        }
    }
}

/// Options dialog class is registered in `options_dlg.rs`; these helpers are shared.
pub fn register_options_class(hinst: windows::Win32::Foundation::HINSTANCE) {
    crate::options_dlg::register_class(hinst);
}

pub use crate::options_dlg::show_options;
