//! Tabbed Options dialog (一般 / 下載 / 連線與 BT / 介面 / 進階).
//!
//! Footer buttons left-to-right: 確定 (apply + close), 取消 (discard un-applied changes), 套用
//! (apply immediately, keep open). When Apply changes the UI language the dialog is reopened
//! with the new language so every label updates at once.

use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::GetSysColorBrush;
use windows::Win32::UI::Controls::{TCIF_TEXT, TCITEMW, TCM_GETCURSEL, TCM_INSERTITEMW, TCN_SELCHANGE};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::commands::{CMD_LIMIT_1024, CMD_LIMIT_128, CMD_LIMIT_256, CMD_LIMIT_512, CMD_LIMIT_NONE};
use crate::i18n::{t, tf, Lang, ALL_LANGS};
use crate::settings::{
    apply_file_associations, assoc_status, default_col_widths, default_download_dir, Settings,
    ASSOC_ITEMS,
};
use crate::shell;
use crate::task::validate_range;
use crate::ui::widgets::*;

pub const OPT_TAB: usize = 500;
const OPT_LANG: usize = 501;
const OPT_DIR: usize = 502;
const OPT_DIR_BROWSE: usize = 503;
const OPT_OPEN_FOLDER: usize = 504;
const OPT_NOTIFY: usize = 505;
const OPT_CONFIRM_EXIT: usize = 506;
const OPT_MONITOR: usize = 507;
const OPT_CLIP_AUTO: usize = 508;
const OPT_MIN_TO_TRAY: usize = 509;
const OPT_CLOSE_TO_TRAY: usize = 510;
const OPT_CONCURRENT: usize = 520;
const OPT_CONN: usize = 521;
const OPT_SPLIT: usize = 522;
const OPT_MINSPLIT: usize = 523;
const OPT_LIMIT: usize = 524;
const OPT_RETRIES: usize = 525;
const OPT_TIMEOUT: usize = 526;
const OPT_RESUME: usize = 527;
const OPT_ALLOC: usize = 528;
const OPT_SHOW_ADD: usize = 529;
const OPT_PROXY_NONE: usize = 540;
const OPT_PROXY_MANUAL: usize = 541;
const OPT_PROXY_TYPE: usize = 542;
const OPT_PROXY_HOST: usize = 543;
const OPT_PROXY_PORT: usize = 544;
const OPT_PROXY_USER: usize = 545;
const OPT_PROXY_PASS: usize = 546;
const OPT_BT_PORT: usize = 548;
const OPT_DHT: usize = 549;
const OPT_LPD: usize = 550;
const OPT_PEX: usize = 551;
const OPT_BT_PEERS: usize = 552;
const OPT_SEED_RATIO: usize = 553;
const OPT_SEED_TIME: usize = 554;
const OPT_SEED_AFTER: usize = 555;
const OPT_SHOW_FLOAT: usize = 560;
const OPT_FLOAT_TOPMOST: usize = 561;
const OPT_REMEMBER: usize = 562;
const OPT_SHOW_DETAILS: usize = 563;
const OPT_SHOW_TRAY: usize = 564;
const OPT_DBL_FILE: usize = 565;
const OPT_DBL_FOLDER: usize = 566;
const OPT_DBL_PROPS: usize = 567;
const OPT_RESET_COLS: usize = 568;
const OPT_ARIA2_PATH: usize = 580;
const OPT_ARIA2_BROWSE: usize = 581;
const OPT_RPC_PORT: usize = 582;
const OPT_SESSION_RESTORE: usize = 583;
const OPT_EXTRA_ARGS: usize = 584;
const OPT_CHECK_ARIA2: usize = 585;
const OPT_APPLY_ASSOC: usize = 586;
const OPT_RESET_ALL: usize = 587;
const OPT_ARIA2_STATUS: usize = 588;
const OPT_ASSOC_BASE: usize = 590; // +0..2 checkboxes; status labels are +10..12
const OPT_CHROME_ENABLE: usize = 600;
const OPT_CHROME_OPEN: usize = 601;
const OPT_CHROME_PATH: usize = 602;
const OPT_CHROME_STATUS: usize = 603;
const OPT_CHROME_GUARD: usize = 604;

const OPT_W: i32 = 744;
const OPT_H: i32 = 660;

const BN_CLICKED_I: u32 = 0;

fn cmd_id(wp: WPARAM) -> usize {
    (wp.0 & 0xFFFF) as usize
}
fn cmd_code(wp: WPARAM) -> u32 {
    ((wp.0 >> 16) & 0xFFFF) as u32
}

#[derive(Default)]
struct OptCtl {
    lang: HWND,
    dir: HWND,
    open_folder: HWND,
    notify: HWND,
    confirm_exit: HWND,
    monitor: HWND,
    clip_auto: HWND,
    min_to_tray: HWND,
    close_to_tray: HWND,
    concurrent: HWND,
    conn: HWND,
    split: HWND,
    min_split: HWND,
    limit: HWND,
    retries: HWND,
    timeout: HWND,
    resume: HWND,
    alloc: HWND,
    show_add: HWND,
    proxy_none: HWND,
    proxy_manual: HWND,
    proxy_type: HWND,
    proxy_host: HWND,
    proxy_port: HWND,
    proxy_user: HWND,
    proxy_pass: HWND,
    bt_port: HWND,
    dht: HWND,
    lpd: HWND,
    pex: HWND,
    bt_peers: HWND,
    seed_ratio: HWND,
    seed_time: HWND,
    seed_after: HWND,
    show_float: HWND,
    float_topmost: HWND,
    remember: HWND,
    show_details: HWND,
    show_tray: HWND,
    dbl_file: HWND,
    dbl_folder: HWND,
    dbl_props: HWND,
    reset_cols: HWND,
    aria2_path: HWND,
    rpc_port: HWND,
    session_restore: HWND,
    extra_args: HWND,
    check_aria2: HWND,
    aria2_status: HWND,
    apply_assoc: HWND,
    reset_all: HWND,
    assoc_cb: [HWND; 3],
    assoc_status: [HWND; 3],
    chrome_enable: HWND,
    chrome_open: HWND,
    chrome_path: HWND,
    chrome_status: HWND,
    chrome_guard: HWND,
}

enum Outcome {
    Ok(Settings),
    Cancel,
    Reopen(Settings),
}

struct OptDlg {
    ui: DialogUi,
    owner: HWND,
    hwnd: HWND,
    draft: Settings,
    applied_lang: u8,
    c: OptCtl,
    pages: [Vec<HWND>; 6],
    outcome: Option<Outcome>,
}

pub fn register_class(hinst: windows::Win32::Foundation::HINSTANCE) {
    let name = crate::util::wide("Dl8OptionsDlg");
    let wc = WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(opt_wndproc),
        hInstance: hinst,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: unsafe { GetSysColorBrush(windows::Win32::Graphics::Gdi::COLOR_BTNFACE) },
        lpszClassName: PCWSTR(name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        let _ = RegisterClassExW(&wc);
    }
}

/// Show the modal options dialog. Returns the applied settings on OK, or `None` on Cancel.
pub fn show_options(owner: HWND, dpi: u32, current: &Settings) -> Option<Settings> {
    let mut draft = current.clone();
    loop {
        match run_options_once(owner, dpi, &draft) {
            Outcome::Ok(s) => return Some(s),
            Outcome::Cancel => return None,
            Outcome::Reopen(d) => {
                draft = d;
            }
        }
    }
}

fn run_options_once(owner: HWND, dpi: u32, current: &Settings) -> Outcome {
    let mut st = Box::new(OptDlg {
        ui: DialogUi::new(dpi),
        owner,
        hwnd: HWND::default(),
        draft: current.clone(),
        applied_lang: current.language,
        c: OptCtl::default(),
        pages: [
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ],
        outcome: None,
    });
    let Some(dlg) = st.ui.create_popup(
        w!("Dl8OptionsDlg"),
        t("選項"),
        OPT_W,
        OPT_H,
        owner,
        0,
        0,
        &*st as *const OptDlg as *const c_void,
    ) else {
        return Outcome::Cancel;
    };
    st.hwnd = dlg;
    build_controls(&mut st);
    load_controls(&st);
    show_page(&mut st, 0);
    unsafe {
        if !owner.0.is_null() {
            let _ = EnableWindow(owner, false);
        }
        let _ = ShowWindow(dlg, SW_SHOW);
        let _ = SetForegroundWindow(dlg);
    }
    crate::dialogs::modal_loop(dlg);
    unsafe {
        if !owner.0.is_null() {
            let _ = EnableWindow(owner, true);
            let _ = SetForegroundWindow(owner);
        }
    }
    // The outcome is written into `st.outcome` before the window is destroyed.
    st.outcome.take().unwrap_or(Outcome::Cancel)
}

fn tab_insert(tab: HWND, idx: usize, text: &str) {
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
}

fn build_controls(st: &mut OptDlg) {
    let dlg = st.hwnd;
    let ui = &st.ui;
    let tab = ui.tab(dlg, 12, 12, OPT_W - 24, OPT_H - 78, OPT_TAB);
    for (i, title) in [t("一般"), t("下載"), t("連線與 BT"), t("介面"), t("進階"), t("整合")]
        .iter()
        .enumerate()
    {
        tab_insert(tab, i, title);
    }
    ui.adopt_tab_background(tab);

    // ---------------- General ----------------
    let mut p = Vec::new();
    p.push(ui.label(dlg, t("語言"), 28, 50, 60, 20));
    let lang = ui.combo(dlg, 96, 45, 200, 200, OPT_LANG);
    for l in ALL_LANGS {
        combo_add(lang, l.native_name());
    }
    p.push(lang);
    p.push(ui.label_gray(dlg, t("選擇介面顯示語言；按「套用」或「確定」後立即生效。"), 308, 50, 400, 20));
    p.push(ui.group(dlg, t("啟動與完成"), 28, 78, 684, 150));
    p.push(ui.label(dlg, t("預設下載資料夾"), 44, 108, 176, 20));
    let dir = ui.edit(dlg, "", 224, 104, 366, 26, OPT_DIR, false, false);
    p.push(dir);
    p.push(ui.button(dlg, t("瀏覽…"), 600, 103, 96, 28, OPT_DIR_BROWSE, false));
    let open_folder = ui.checkbox(dlg, t("完成後開啟目的地資料夾"), 44, 140, 480, 22, OPT_OPEN_FOLDER);
    p.push(open_folder);
    let notify = ui.checkbox(dlg, t("完成時顯示通知"), 44, 164, 480, 22, OPT_NOTIFY);
    p.push(notify);
    let confirm_exit = ui.checkbox(dlg, t("有待完成任務時關閉前確認"), 44, 188, 480, 22, OPT_CONFIRM_EXIT);
    p.push(confirm_exit);
    p.push(ui.group(dlg, t("剪貼簿"), 28, 238, 684, 130));
    let monitor = ui.checkbox(dlg, t("監視剪貼簿"), 44, 266, 480, 22, OPT_MONITOR);
    p.push(monitor);
    let clip_auto = ui.checkbox(dlg, t("複製連結後直接開始下載（不顯示新增下載對話框）"), 44, 290, 560, 22, OPT_CLIP_AUTO);
    p.push(clip_auto);
    p.push(ui.label_gray(dlg, t("開啟監視剪貼簿後，複製 http、https、ftp 或 magnet 連結會自動新增下載；未勾選直接開始時會先開啟「新增下載」對話框。"), 44, 318, 650, 40));
    p.push(ui.group(dlg, t("系統匣"), 28, 378, 684, 126));
    let min_to_tray = ui.checkbox(dlg, t("最小化到系統匣"), 44, 406, 480, 22, OPT_MIN_TO_TRAY);
    p.push(min_to_tray);
    let close_to_tray = ui.checkbox(dlg, t("關閉主視窗時最小化到系統匣"), 44, 430, 480, 22, OPT_CLOSE_TO_TRAY);
    p.push(close_to_tray);
    p.push(ui.label_gray(dlg, t("只有從系統匣圖示選單按「結束」（或檔案 → 結束）才會真正關閉程式與 aria2c.exe。"), 44, 458, 650, 36));
    st.pages[0] = p;
    st.c.lang = lang;
    st.c.dir = dir;
    st.c.open_folder = open_folder;
    st.c.notify = notify;
    st.c.confirm_exit = confirm_exit;
    st.c.monitor = monitor;
    st.c.clip_auto = clip_auto;
    st.c.min_to_tray = min_to_tray;
    st.c.close_to_tray = close_to_tray;

    // ---------------- Download ----------------
    let mut p = Vec::new();
    p.push(ui.group(dlg, t("連線"), 28, 48, 684, 206));
    let row = |p: &mut Vec<HWND>, y: i32, label: &str, val: &str, id: usize, hint: &str, edit_w: i32| -> HWND {
        p.push(ui.label(dlg, label, 44, y + 4, 200, 20));
        let e = ui.edit(dlg, val, 250, y, edit_w, 26, id, false, false);
        p.push(e);
        p.push(ui.label_gray(dlg, hint, 250 + edit_w + 10, y + 4, 380 - edit_w, 20));
        e
    };
    let concurrent = row(&mut p, 74, t("同時下載數"), "", OPT_CONCURRENT, t("（1–16）"), 64);
    let conn = row(&mut p, 106, t("每伺服器最大連線"), "", OPT_CONN, t("（1–16）"), 64);
    let split = row(&mut p, 138, t("預設分割數"), "", OPT_SPLIT, t("（1–16）"), 64);
    let min_split = row(&mut p, 170, t("最小分割大小"), "", OPT_MINSPLIT, t("MB（1–16）"), 64);
    let limit = row(&mut p, 202, t("全域最大下載速度"), "", OPT_LIMIT, t("KB/s（0 = 不限）"), 92);
    p.push(ui.group(dlg, t("重試與逾時"), 28, 264, 684, 112));
    let retries = row(&mut p, 290, t("自動重試次數"), "", OPT_RETRIES, t("（1–100）"), 64);
    let timeout = row(&mut p, 322, t("逾時"), "", OPT_TIMEOUT, t("秒（1–600）"), 64);
    p.push(ui.group(dlg, t("檔案"), 28, 386, 684, 122));
    let resume = ui.checkbox(dlg, t("續傳（接續未完成的下載）"), 44, 414, 380, 22, OPT_RESUME);
    p.push(resume);
    p.push(ui.label(dlg, t("檔案配置"), 44, 447, 110, 20));
    let alloc = ui.combo(dlg, 250, 442, 200, 200, OPT_ALLOC);
    combo_add(alloc, t("無（none）"));
    combo_add(alloc, "prealloc");
    combo_add(alloc, "trunc");
    combo_add(alloc, "falloc");
    p.push(alloc);
    let show_add = ui.checkbox(dlg, t("新增時顯示確認對話框"), 470, 414, 236, 22, OPT_SHOW_ADD);
    p.push(show_add);
    st.pages[1] = p;
    st.c.concurrent = concurrent;
    st.c.conn = conn;
    st.c.split = split;
    st.c.min_split = min_split;
    st.c.limit = limit;
    st.c.retries = retries;
    st.c.timeout = timeout;
    st.c.resume = resume;
    st.c.alloc = alloc;
    st.c.show_add = show_add;

    // ---------------- Connection & BT ----------------
    let mut p = Vec::new();
    p.push(ui.group(dlg, t("Proxy"), 28, 48, 684, 186));
    let proxy_none = ui.radio(dlg, t("不使用"), 44, 76, 90, 22, OPT_PROXY_NONE);
    let proxy_manual = ui.radio(dlg, t("手動"), 140, 76, 90, 22, OPT_PROXY_MANUAL);
    p.push(proxy_none);
    p.push(proxy_manual);
    p.push(ui.label(dlg, t("類型"), 250, 78, 40, 20));
    let proxy_type = ui.combo(dlg, 296, 73, 130, 160, OPT_PROXY_TYPE);
    combo_add(proxy_type, "HTTP");
    combo_add(proxy_type, "SOCKS5");
    p.push(proxy_type);
    p.push(ui.label(dlg, t("主機"), 44, 110, 70, 20));
    let proxy_host = ui.edit(dlg, "", 120, 106, 250, 26, OPT_PROXY_HOST, false, false);
    p.push(proxy_host);
    p.push(ui.label(dlg, t("埠"), 390, 110, 30, 20));
    let proxy_port = ui.edit(dlg, "", 424, 106, 70, 26, OPT_PROXY_PORT, false, false);
    p.push(proxy_port);
    p.push(ui.label(dlg, t("帳號"), 44, 142, 70, 20));
    let proxy_user = ui.edit(dlg, "", 120, 138, 180, 26, OPT_PROXY_USER, false, false);
    p.push(proxy_user);
    p.push(ui.label(dlg, t("密碼"), 320, 142, 40, 20));
    let proxy_pass = ui.edit(dlg, "", 368, 138, 180, 26, OPT_PROXY_PASS, false, false);
    p.push(proxy_pass);
    p.push(ui.label_gray(dlg, t("Proxy 套用於所有 HTTP／HTTPS／FTP 下載（aria2 的 --all-proxy）。不支援 PAC 或系統 Proxy 自動偵測。"), 44, 180, 650, 34));
    p.push(ui.group(dlg, t("BitTorrent"), 28, 244, 684, 250));
    p.push(ui.label(dlg, t("BT 監聽埠"), 44, 274, 170, 20));
    let bt_port = ui.edit(dlg, "", 250, 270, 70, 26, OPT_BT_PORT, false, false);
    p.push(bt_port);
    p.push(ui.label_gray(dlg, t("（0 = 自動，1024–65535）"), 330, 274, 300, 20));
    let dht = ui.checkbox(dlg, t("啟用 DHT"), 44, 304, 140, 22, OPT_DHT);
    let lpd = ui.checkbox(dlg, t("啟用 LPD"), 190, 304, 140, 22, OPT_LPD);
    let pex = ui.checkbox(dlg, t("啟用 PEX（Peer Exchange）"), 336, 304, 280, 22, OPT_PEX);
    p.push(dht);
    p.push(lpd);
    p.push(pex);
    p.push(ui.label(dlg, t("BT 最大 peers"), 44, 336, 170, 20));
    let bt_peers = ui.edit(dlg, "", 250, 332, 70, 26, OPT_BT_PEERS, false, false);
    p.push(bt_peers);
    p.push(ui.label_gray(dlg, t("（1–500）"), 330, 336, 200, 20));
    p.push(ui.label(dlg, t("做種比例"), 44, 368, 170, 20));
    let seed_ratio = ui.edit(dlg, "", 250, 364, 70, 26, OPT_SEED_RATIO, false, false);
    p.push(seed_ratio);
    p.push(ui.label_gray(dlg, t("（0–100，0 = 不限）"), 330, 368, 300, 20));
    p.push(ui.label(dlg, t("做種時間"), 44, 400, 170, 20));
    let seed_time = ui.edit(dlg, "", 250, 396, 70, 26, OPT_SEED_TIME, false, false);
    p.push(seed_time);
    p.push(ui.label_gray(dlg, t("分鐘（0 = 不限）"), 330, 400, 300, 20));
    let seed_after = ui.checkbox(dlg, t("完成後做種（BT）"), 44, 434, 400, 22, OPT_SEED_AFTER);
    p.push(seed_after);
    st.pages[2] = p;
    st.c.proxy_none = proxy_none;
    st.c.proxy_manual = proxy_manual;
    st.c.proxy_type = proxy_type;
    st.c.proxy_host = proxy_host;
    st.c.proxy_port = proxy_port;
    st.c.proxy_user = proxy_user;
    st.c.proxy_pass = proxy_pass;
    st.c.bt_port = bt_port;
    st.c.dht = dht;
    st.c.lpd = lpd;
    st.c.pex = pex;
    st.c.bt_peers = bt_peers;
    st.c.seed_ratio = seed_ratio;
    st.c.seed_time = seed_time;
    st.c.seed_after = seed_after;

    // ---------------- Interface ----------------
    let mut p = Vec::new();
    p.push(ui.group(dlg, t("懸浮窗與系統匣"), 28, 48, 684, 150));
    let show_float = ui.checkbox(dlg, t("顯示懸浮窗"), 44, 78, 300, 22, OPT_SHOW_FLOAT);
    let float_topmost = ui.checkbox(dlg, t("懸浮窗置頂"), 44, 102, 300, 22, OPT_FLOAT_TOPMOST);
    let show_tray = ui.checkbox(dlg, t("顯示系統匣圖示"), 44, 126, 300, 22, OPT_SHOW_TRAY);
    p.push(show_float);
    p.push(float_topmost);
    p.push(show_tray);
    p.push(ui.label_gray(dlg, t("懸浮窗可拖放連結與 .torrent 檔案，單擊或雙擊可叫出主視窗。"), 360, 78, 340, 56));
    p.push(ui.group(dlg, t("視窗與清單"), 28, 208, 684, 180));
    let remember = ui.checkbox(dlg, t("記住視窗與欄位"), 44, 238, 300, 22, OPT_REMEMBER);
    let show_details = ui.checkbox(dlg, t("顯示詳細資訊面板"), 44, 262, 300, 22, OPT_SHOW_DETAILS);
    p.push(remember);
    p.push(show_details);
    p.push(ui.label(dlg, t("雙擊動作"), 44, 296, 80, 20));
    let dbl_file = ui.radio(dlg, t("開啟檔案"), 130, 294, 100, 22, OPT_DBL_FILE);
    let dbl_folder = ui.radio(dlg, t("開啟資料夾"), 240, 294, 110, 22, OPT_DBL_FOLDER);
    let dbl_props = ui.radio(dlg, t("顯示內容"), 360, 294, 110, 22, OPT_DBL_PROPS);
    p.push(dbl_file);
    p.push(dbl_folder);
    p.push(dbl_props);
    let reset_cols = ui.button(dlg, t("重設欄寬"), 44, 334, 140, 28, OPT_RESET_COLS, false);
    p.push(reset_cols);
    p.push(ui.label_gray(dlg, t("介面選項在按「套用」或「確定」後立即生效。"), 44, 366, 650, 20));
    st.pages[3] = p;
    st.c.show_float = show_float;
    st.c.float_topmost = float_topmost;
    st.c.show_tray = show_tray;
    st.c.remember = remember;
    st.c.show_details = show_details;
    st.c.dbl_file = dbl_file;
    st.c.dbl_folder = dbl_folder;
    st.c.dbl_props = dbl_props;
    st.c.reset_cols = reset_cols;

    // ---------------- Advanced ----------------
    let mut p = Vec::new();
    p.push(ui.group(dlg, t("aria2"), 28, 48, 684, 216));
    p.push(ui.label(dlg, t("aria2c 路徑"), 44, 78, 100, 20));
    let aria2_path = ui.edit(dlg, "", 150, 74, 430, 26, OPT_ARIA2_PATH, false, false);
    p.push(aria2_path);
    p.push(ui.button(dlg, t("瀏覽…"), 592, 73, 100, 28, OPT_ARIA2_BROWSE, false));
    p.push(ui.label_gray(dlg, t("留空 = 優先使用 dl8.exe 同資料夾的 aria2c.exe，其次為 PATH 與自訂路徑。"), 150, 104, 540, 18));
    p.push(ui.label(dlg, t("RPC 埠"), 44, 134, 100, 20));
    let rpc_port = ui.edit(dlg, "", 150, 130, 70, 26, OPT_RPC_PORT, false, false);
    p.push(rpc_port);
    p.push(ui.label_gray(dlg, t("0 = 自動選擇可用埠；固定通常為 6800"), 232, 134, 380, 20));
    let session_restore = ui.checkbox(dlg, t("session 保存與還原（重新開啟後接續未完成的下載）"), 44, 164, 600, 22, OPT_SESSION_RESTORE);
    p.push(session_restore);
    p.push(ui.label(dlg, t("額外 aria2 參數"), 44, 198, 100, 20));
    let extra_args = ui.edit(dlg, "", 150, 194, 542, 26, OPT_EXTRA_ARGS, false, false);
    p.push(extra_args);
    p.push(ui.label_gray(dlg, t("例如 --all-proxy=http://127.0.0.1:8080 --user-agent=MyUA（留空 = 無）"), 44, 226, 650, 30));
    p.push(ui.group(dlg, t("aria2 狀態"), 28, 272, 684, 76));
    p.push(ui.label(dlg, t("aria2 版本與狀態："), 44, 300, 130, 20));
    let aria2_status = ui.label(dlg, "", 178, 300, 400, 20);
    p.push(aria2_status);
    let check_aria2 = ui.button(dlg, t("重新檢查"), 592, 295, 100, 28, OPT_CHECK_ARIA2, false);
    p.push(check_aria2);
    st.pages[4] = p;
    st.c.aria2_path = aria2_path;
    st.c.rpc_port = rpc_port;
    st.c.session_restore = session_restore;
    st.c.extra_args = extra_args;
    st.c.check_aria2 = check_aria2;
    st.c.aria2_status = aria2_status;

    // ---------------- Integration (file associations + Chrome) ----------------
    let mut p = Vec::new();
    p.push(ui.group(dlg, t("檔案關聯"), 28, 48, 684, 164));
    let mut assoc_cb = [HWND::default(); 3];
    let mut assoc_status_h = [HWND::default(); 3];
    for (i, item) in ASSOC_ITEMS.iter().enumerate() {
        let y = 74 + i as i32 * 24;
        let cb = ui.checkbox(dlg, t(item.label), 44, y, 240, 22, OPT_ASSOC_BASE + i);
        let stl = ui.label_gray(dlg, "", 290, y + 2, 410, 18);
        p.push(cb);
        p.push(stl);
        assoc_cb[i] = cb;
        assoc_status_h[i] = stl;
    }
    let apply_assoc = ui.button(dlg, t("套用關聯"), 44, 156, 118, 28, OPT_APPLY_ASSOC, false);
    p.push(apply_assoc);
    p.push(ui.label_gray(dlg, t("勾選要由 DL8 開啟的類型，再按「套用關聯」。取消勾選並套用會還原先前的登錄值；絕不更動其他程式的設定。"), 176, 150, 524, 44));

    p.push(ui.group(dlg, t("Chrome 整合"), 28, 224, 684, 334));
    let chrome_enable = ui.checkbox(dlg, t("啟用 Chrome 整合（攔截 Chrome 下載並交給 DL8）"), 44, 254, 620, 22, OPT_CHROME_ENABLE);
    p.push(chrome_enable);
    p.push(ui.label_gray(dlg, t("啟用後按「套用」或「確定」會註冊 Chrome 原生訊息主機，並把擴充功能寫到本機資料夾。擴充功能會攔截 http／https／ftp 下載與右鍵連結，直接交給 DL8。"), 44, 280, 650, 40));
    let chrome_guard = ui.checkbox(dlg, t("啟用防爆閘（異常大量下載時暫停 Chrome 攔截與自動新增）"), 44, 324, 650, 22, OPT_CHROME_GUARD);
    p.push(chrome_guard);
    p.push(ui.label_gray(dlg, t("防爆閘：Chrome 10 秒內超過 6 次攔截會自動暫停攔截；DL8 10 秒內最多自動新增 20 項。取消勾選可停用（Chrome 歷史重播過濾仍保持啟用）。"), 44, 348, 650, 42));
    p.push(ui.label(dlg, t("擴充功能資料夾："), 44, 398, 116, 20));
    let chrome_path = ui.edit(dlg, &crate::chrome::extension_dir().to_string_lossy(), 162, 394, 400, 26, OPT_CHROME_PATH, false, true);
    p.push(chrome_path);
    let chrome_open = ui.button(dlg, t("開啟資料夾"), 574, 393, 108, 28, OPT_CHROME_OPEN, false);
    p.push(chrome_open);
    p.push(ui.label(dlg, t("狀態："), 44, 436, 50, 20));
    let chrome_status = ui.label_gray(dlg, "", 98, 436, 590, 20);
    if !chrome_status.0.is_null() {
        unsafe {
            SetWindowLongPtrW(chrome_status, GWLP_ID, OPT_CHROME_STATUS as isize);
        }
    }
    p.push(chrome_status);
    p.push(ui.label_gray(
        dlg,
        &tf(
            "安裝步驟：\n1. 按「開啟資料夾」開啟已寫出的擴充功能資料夾。\n2. 在 Chrome 網址列輸入 chrome://extensions/ 並開啟「開發者模式」。\n3. 按「載入未封裝項目」，選擇上方資料夾（擴充功能 ID：{}）。",
            &[crate::chrome::CHROME_EXTENSION_ID],
        ),
        44, 464, 650, 82,
    ));
    st.pages[5] = p;
    st.c.apply_assoc = apply_assoc;
    st.c.assoc_cb = assoc_cb;
    st.c.assoc_status = assoc_status_h;
    st.c.chrome_enable = chrome_enable;
    st.c.chrome_open = chrome_open;
    st.c.chrome_path = chrome_path;
    st.c.chrome_status = chrome_status;
    st.c.chrome_guard = chrome_guard;

    // ---------------- Footer ----------------
    let reset_all = ui.button(dlg, t("重設所有設定"), 24, OPT_H - 46, 150, 30, OPT_RESET_ALL, false);
    st.c.reset_all = reset_all;
    let _ = ui.button(dlg, t("確定"), OPT_W - 312, OPT_H - 46, 92, 30, crate::dialogs::ID_OK, true);
    let _ = ui.button(dlg, t("取消"), OPT_W - 208, OPT_H - 46, 92, 30, crate::dialogs::ID_CANCEL, false);
    let _ = ui.button(dlg, t("套用"), OPT_W - 104, OPT_H - 46, 92, 30, crate::dialogs::ID_APPLY, false);
}

fn load_controls(st: &OptDlg) {
    let d = &st.draft;
    let c = &st.c;
    unsafe {
        // General
        combo_set_sel(c.lang, d.language.min(3) as usize);
        set_text(c.dir, &d.default_dir);
        set_checked(c.open_folder, d.open_folder_on_complete);
        set_checked(c.notify, d.notify_on_complete);
        set_checked(c.confirm_exit, d.confirm_exit_active);
        set_checked(c.monitor, d.monitor_clipboard);
        set_checked(c.clip_auto, d.clipboard_auto_start);
        set_checked(c.min_to_tray, d.minimize_to_tray);
        set_checked(c.close_to_tray, d.close_to_tray);
        // Download
        set_text(c.concurrent, &d.max_concurrent.to_string());
        set_text(c.conn, &d.max_conn_per_server.to_string());
        set_text(c.split, &d.default_split.to_string());
        set_text(c.min_split, &d.min_split_size_mb.to_string());
        set_text(c.limit, &d.max_overall_limit_kb.to_string());
        set_text(c.retries, &d.max_retries.to_string());
        set_text(c.timeout, &d.timeout_secs.to_string());
        set_checked(c.resume, d.resume);
        combo_set_sel(c.alloc, d.file_allocation.min(3) as usize);
        set_checked(c.show_add, d.show_add_dialog);
        // Connection & BT
        let manual = d.proxy_mode != 0;
        set_checked(c.proxy_none, !manual);
        set_checked(c.proxy_manual, manual);
        combo_set_sel(c.proxy_type, if d.proxy_mode == 2 { 1 } else { 0 });
        set_text(c.proxy_host, &d.proxy_host);
        set_text(c.proxy_port, &if d.proxy_port == 0 { String::new() } else { d.proxy_port.to_string() });
        set_text(c.proxy_user, &d.proxy_user);
        set_text(c.proxy_pass, &d.proxy_pass);
        set_text(c.bt_port, &if d.bt_listen_port == 0 { String::new() } else { d.bt_listen_port.to_string() });
        set_checked(c.dht, d.bt_dht);
        set_checked(c.lpd, d.bt_lpd);
        set_checked(c.pex, d.bt_pex);
        set_text(c.bt_peers, &d.bt_max_peers.to_string());
        set_text(c.seed_ratio, &format!("{:.2}", d.seed_ratio));
        set_text(c.seed_time, &d.seed_time_min.to_string());
        set_checked(c.seed_after, d.seed_after_complete);
        // Interface
        set_checked(c.show_float, d.show_float);
        set_checked(c.float_topmost, d.float_topmost);
        set_checked(c.remember, d.remember_window);
        set_checked(c.show_details, d.show_details);
        set_checked(c.show_tray, d.show_tray_icon);
        set_checked(c.dbl_file, d.dblclick_action == 0);
        set_checked(c.dbl_folder, d.dblclick_action == 1);
        set_checked(c.dbl_props, d.dblclick_action == 2);
        // Advanced
        set_text(c.aria2_path, &d.aria2_path);
        set_text(c.rpc_port, &if d.rpc_port == 0 { String::new() } else { d.rpc_port.to_string() });
        set_checked(c.session_restore, d.session_restore);
        set_text(c.extra_args, &d.extra_args);
        // Association state comes from the registry, not from Settings.
        for (i, item) in ASSOC_ITEMS.iter().enumerate() {
            let s = assoc_status(item);
            set_checked(c.assoc_cb[i], s.is_ours);
            set_text(c.assoc_status[i], &s.text);
        }
        // Chrome integration
        set_checked(c.chrome_enable, d.chrome_integration);
        set_checked(c.chrome_guard, d.chrome_burst_guard);
        set_text(c.chrome_path, &crate::chrome::extension_dir().to_string_lossy());
    }
    update_proxy_enabled(st);
    update_aria2_status_label(st, None);
    update_chrome_status(st);
}

fn update_chrome_status(st: &OptDlg) {
    let enabled = checked(st.c.chrome_enable);
    set_text(st.c.chrome_status, &crate::chrome::status_text(enabled));
}

fn update_proxy_enabled(st: &OptDlg) {
    let manual = crate::ui::widgets::checked(st.c.proxy_manual);
    for h in [
        st.c.proxy_type,
        st.c.proxy_host,
        st.c.proxy_port,
        st.c.proxy_user,
        st.c.proxy_pass,
    ] {
        enable(h, manual);
    }
}

fn update_aria2_status_label(st: &OptDlg, override_text: Option<String>) {
    let text = match override_text {
        Some(s) => s,
        None => crate::app::with_app(st.owner, |app| {
            if app.worker_connected {
                if app.aria2_version.is_empty() {
                    t("已連線").to_string()
                } else {
                    tf("{}（已連線）", &[&app.aria2_version])
                }
            } else if app.aria2_error.is_empty() {
                t("未連線").to_string()
            } else {
                tf("未連線：{}", &[&app.aria2_error])
            }
        })
        .unwrap_or_default(),
    };
    set_text(st.c.aria2_status, &text);
}

fn show_page(st: &mut OptDlg, page: usize) {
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

/// Read and validate all controls into a new Settings value.
fn read_controls(st: &OptDlg) -> Result<Settings, String> {
    let c = &st.c;
    let mut s = st.draft.clone();
    s.language = combo_sel(c.lang).unwrap_or(0).min(3) as u8;
    s.default_dir = get_text(c.dir).trim().to_string();
    if s.default_dir.is_empty() {
        return Err(t("請選擇預設下載資料夾。").to_string());
    }
    s.open_folder_on_complete = checked(c.open_folder);
    s.notify_on_complete = checked(c.notify);
    s.confirm_exit_active = checked(c.confirm_exit);
    s.monitor_clipboard = checked(c.monitor);
    s.clipboard_auto_start = checked(c.clip_auto);
    s.minimize_to_tray = checked(c.min_to_tray);
    s.close_to_tray = checked(c.close_to_tray);
    s.max_concurrent = validate_range(&get_text(c.concurrent), 1, 16, t("同時下載數"))? as u32;
    s.max_conn_per_server = validate_range(&get_text(c.conn), 1, 16, t("每伺服器最大連線"))? as u32;
    s.default_split = validate_range(&get_text(c.split), 1, 16, t("預設分割數"))? as u32;
    s.min_split_size_mb = validate_range(&get_text(c.min_split), 1, 16, t("最小分割大小"))? as u32;
    s.max_overall_limit_kb = validate_range(&get_text(c.limit), 0, 1_000_000, t("全域最大下載速度"))? as u32;
    s.max_retries = validate_range(&get_text(c.retries), 1, 100, t("自動重試次數"))? as u32;
    s.timeout_secs = validate_range(&get_text(c.timeout), 1, 600, t("逾時"))? as u32;
    s.resume = checked(c.resume);
    s.file_allocation = combo_sel(c.alloc).unwrap_or(0).min(3) as u8;
    s.show_add_dialog = checked(c.show_add);

    let manual = checked(c.proxy_manual);
    if manual {
        let host = get_text(c.proxy_host).trim().to_string();
        if host.is_empty() {
            return Err(t("請輸入 Proxy 主機位址。").to_string());
        }
        let port_txt = get_text(c.proxy_port);
        let port = validate_range(&port_txt, 1, 65535, t("Proxy 埠"))
            .map_err(|_| t("請輸入有效的 Proxy 埠（1–65535）。").to_string())?;
        s.proxy_mode = if combo_sel(c.proxy_type).unwrap_or(0) == 1 { 2 } else { 1 };
        s.proxy_host = host;
        s.proxy_port = port as u16;
        s.proxy_user = get_text(c.proxy_user);
        s.proxy_pass = get_text(c.proxy_pass);
    } else {
        s.proxy_mode = 0;
        s.proxy_host = get_text(c.proxy_host).trim().to_string();
        s.proxy_port = get_text(c.proxy_port).trim().parse::<u16>().unwrap_or(0);
        s.proxy_user = get_text(c.proxy_user);
        s.proxy_pass = get_text(c.proxy_pass);
    }

    let bt_port_txt = get_text(c.bt_port);
    let bt_port = if bt_port_txt.trim().is_empty() {
        0
    } else {
        validate_range(&bt_port_txt, 0, 65535, t("BT 監聽埠"))? as u32
    };
    if bt_port != 0 && bt_port < 1024 {
        return Err(t("BT 監聽埠必須是 0（自動）或 1024–65535。").to_string());
    }
    s.bt_listen_port = bt_port as u16;
    s.bt_dht = checked(c.dht);
    s.bt_lpd = checked(c.lpd);
    s.bt_pex = checked(c.pex);
    s.bt_max_peers = validate_range(&get_text(c.bt_peers), 1, 500, t("BT 最大 peers"))? as u32;
    let ratio_txt = get_text(c.seed_ratio).trim().replace(',', ".");
    let ratio: f64 = ratio_txt
        .parse()
        .map_err(|_| t("做種比例必須是 0 到 100 之間的數字。").to_string())?;
    if !ratio.is_finite() || !(0.0..=100.0).contains(&ratio) {
        return Err(t("做種比例必須是 0 到 100 之間的數字。").to_string());
    }
    s.seed_ratio = ratio;
    s.seed_time_min = validate_range(&get_text(c.seed_time), 0, 525_600, t("做種時間"))? as u32;
    s.seed_after_complete = checked(c.seed_after);

    s.show_float = checked(c.show_float);
    s.float_topmost = checked(c.float_topmost);
    s.remember_window = checked(c.remember);
    s.show_details = checked(c.show_details);
    s.show_tray_icon = checked(c.show_tray);
    s.dblclick_action = if checked(c.dbl_props) {
        2
    } else if checked(c.dbl_folder) {
        1
    } else {
        0
    };

    let aria2_path = get_text(c.aria2_path).trim().to_string();
    if !aria2_path.is_empty() && !Path::new(&aria2_path).is_file() {
        return Err(tf("找不到指定的 aria2c.exe：{}", &[&aria2_path]));
    }
    s.aria2_path = aria2_path;
    let rpc_txt = get_text(c.rpc_port);
    let rpc = if rpc_txt.trim().is_empty() {
        0
    } else {
        validate_range(&rpc_txt, 0, 65535, t("RPC 埠"))? as u32
    };
    if rpc != 0 && rpc < 1024 {
        return Err(t("RPC 埠必須是 0（自動）或 1024–65535。").to_string());
    }
    s.rpc_port = rpc as u16;
    s.session_restore = checked(c.session_restore);
    s.extra_args = get_text(c.extra_args).trim().to_string();
    s.chrome_integration = checked(c.chrome_enable);
    s.chrome_burst_guard = checked(c.chrome_guard);
    s.sanitize();
    Ok(s)
}

/// Apply the edited settings immediately. Returns whether the UI language changed, or an error
/// (e.g. Chrome integration registration failed) while leaving the previous settings active.
fn apply_draft(st: &mut OptDlg, draft: Settings) -> Result<bool, String> {
    let lang_changed = draft.language != st.applied_lang;
    crate::app::apply_settings_from_dialog(st.owner, draft.clone())?;
    st.applied_lang = draft.language;
    st.draft = draft;
    Ok(lang_changed)
}

unsafe extern "system" fn opt_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    {
        if msg == WM_NCCREATE {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OptDlg;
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
                        crate::dialogs::ID_OK => match read_controls(st) {
                            Ok(draft) => match apply_draft(st, draft) {
                                Ok(_) => {
                                    st.outcome = Some(Outcome::Ok(st.draft.clone()));
                                    let _ = DestroyWindow(hwnd);
                                }
                                Err(e) => crate::dialogs::msg_error(hwnd, &e),
                            },
                            Err(e) => crate::dialogs::msg_error(hwnd, &e),
                        },
                        crate::dialogs::ID_CANCEL => {
                            st.outcome = Some(Outcome::Cancel);
                            let _ = DestroyWindow(hwnd);
                        }
                        crate::dialogs::ID_APPLY => match read_controls(st) {
                            Ok(draft) => match apply_draft(st, draft) {
                                Ok(lang_changed) => {
                                    if lang_changed {
                                        // Reopen the dialog in the new language with the applied values.
                                        st.outcome = Some(Outcome::Reopen(st.draft.clone()));
                                        let _ = DestroyWindow(hwnd);
                                    } else {
                                        update_proxy_enabled(st);
                                        update_aria2_status_label(st, None);
                                        update_chrome_status(st);
                                    }
                                }
                                Err(e) => crate::dialogs::msg_error(hwnd, &e),
                            },
                            Err(e) => crate::dialogs::msg_error(hwnd, &e),
                        },
                        OPT_CHROME_ENABLE => update_chrome_status(st),
                        OPT_CHROME_OPEN => {
                            if let Err(e) = crate::chrome::open_extension_folder() {
                                crate::dialogs::msg_error(hwnd, &e);
                            }
                        }
                        OPT_DIR_BROWSE => {
                            let cur = get_text(st.c.dir);
                            let start = if cur.trim().is_empty() { None } else { Some(Path::new(cur.trim())) };
                            if let Some(p) = shell::pick_folder(hwnd, t("選擇預設下載資料夾"), start) {
                                set_text(st.c.dir, &p.to_string_lossy());
                            }
                        }
                        OPT_ARIA2_BROWSE => {
                            let cur = get_text(st.c.aria2_path);
                            let start = Path::new(cur.trim()).parent().map(|p| p.to_path_buf());
                            if let Some(p) = shell::pick_file(
                                hwnd,
                                t("選擇 aria2c.exe"),
                                t("執行檔 (*.exe)"),
                                "*.exe",
                                start.as_deref(),
                            ) {
                                set_text(st.c.aria2_path, &p.to_string_lossy());
                            }
                        }
                        OPT_PROXY_NONE => {
                            set_checked(st.c.proxy_none, true);
                            set_checked(st.c.proxy_manual, false);
                            update_proxy_enabled(st);
                        }
                        OPT_PROXY_MANUAL => {
                            set_checked(st.c.proxy_none, false);
                            set_checked(st.c.proxy_manual, true);
                            update_proxy_enabled(st);
                        }
                        OPT_RESET_COLS => {
                            let widths = default_col_widths();
                            st.draft.col_widths = widths.clone();
                            crate::app::apply_column_widths_from_dialog(st.owner, &widths);
                        }
                        OPT_CHECK_ARIA2 => {
                            let custom = get_text(st.c.aria2_path);
                            let text = match crate::worker::resolve_aria2_exe(&custom) {
                                Ok(p) => {
                                    let ver = crate::app::with_app(st.owner, |app| app.aria2_version.clone()).unwrap_or_default();
                                    if ver.is_empty() {
                                        tf("找到 aria2c.exe：{}", &[&p.to_string_lossy()])
                                    } else {
                                        tf("找到 aria2c.exe：{}（版本 {}）", &[&p.to_string_lossy(), &ver])
                                    }
                                }
                                Err(e) => e,
                            };
                            update_aria2_status_label(st, Some(text));
                        }
                        OPT_APPLY_ASSOC => {
                            let mut checks: Vec<(&'static str, bool)> = Vec::new();
                            for (i, item) in ASSOC_ITEMS.iter().enumerate() {
                                checks.push((item.id, checked(st.c.assoc_cb[i])));
                            }
                            let report = apply_file_associations(&checks);
                            for (i, item) in ASSOC_ITEMS.iter().enumerate() {
                                let s = assoc_status(item);
                                set_checked(st.c.assoc_cb[i], s.is_ours);
                                set_text(st.c.assoc_status[i], &s.text);
                            }
                            let msg = if report.checked == 0 {
                                t("已移除 DL8 的關聯登錄。").to_string()
                            } else if report.ours == report.checked {
                                tf("已套用 {} 個類型：現在由 DL8 開啟。", &[&report.checked.to_string()])
                            } else {
                                tf(
                                    "已套用：{} 個由 DL8 開啟。\n{} 個類型仍由其他程式開啟，請到 Windows「預設應用程式」設定中選擇 DL8。",
                                    &[
                                        &report.ours.to_string(),
                                        &(report.checked - report.ours).to_string(),
                                    ],
                                )
                            };
                            crate::dialogs::msg_info(hwnd, &msg);
                        }
                        OPT_RESET_ALL => {
                            if crate::dialogs::msg_confirm(
                                hwnd,
                                t("確定要重設所有設定嗎？\n所有選項（含語言、下載資料夾與速度限制）都會恢復預設值，此動作無法復原。"),
                            ) {
                                crate::settings::Settings::reset_all();
                                let fresh = Settings::default();
                                let fresh_path = default_download_dir();
                                let _ = fresh_path;
                                let mut fresh = fresh;
                                fresh.sanitize();
                                match apply_draft(st, fresh.clone()) {
                                    Ok(_) => {
                                        // Reopen so every control shows the default values (and new language).
                                        st.outcome = Some(Outcome::Reopen(fresh));
                                        let _ = DestroyWindow(hwnd);
                                    }
                                    Err(e) => crate::dialogs::msg_error(hwnd, &e),
                                }
                            }
                        }
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_NOTIFY => {
                let nm = &*(lparam.0 as *const windows::Win32::UI::Controls::NMHDR);
                if nm.idFrom == OPT_TAB && nm.code == TCN_SELCHANGE {
                    let sel = SendMessageW(nm.hwndFrom, TCM_GETCURSEL, None, None).0 as usize;
                    if sel < 6 {
                        show_page(st, sel);
                    }
                }
                LRESULT(0)
            }
            WM_CTLCOLORSTATIC => st.ui.ctlcolor(wparam, lparam, false),
            WM_CTLCOLOREDIT => st.ui.ctlcolor(wparam, lparam, true),
            WM_CLOSE => {
                st.outcome = Some(Outcome::Cancel);
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Marker so the speed limit command ids stay referenced (used by app.rs presets).
#[allow(dead_code)]
fn _limit_cmds() -> [u32; 5] {
    [CMD_LIMIT_NONE, CMD_LIMIT_128, CMD_LIMIT_256, CMD_LIMIT_512, CMD_LIMIT_1024]
}

#[allow(dead_code)]
fn _langs() -> [Lang; 4] {
    ALL_LANGS
}
