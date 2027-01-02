//! Command identifiers shared by the menu, toolbar, accelerators and context menus, plus the
//! custom window messages used for worker/tray/clipboard notifications.

use windows::Win32::UI::WindowsAndMessaging::WM_APP;

// File
pub const CMD_ADD: u32 = 1001;
pub const CMD_ADD_CLIPBOARD: u32 = 1002;
pub const CMD_IMPORT_URLS: u32 = 1003;
pub const CMD_EXIT: u32 = 1004;
// Edit
pub const CMD_SELECT_ALL: u32 = 1010;
pub const CMD_COPY_URL: u32 = 1011;
pub const CMD_PASTE_ADD: u32 = 1012;
pub const CMD_COPY_PATH: u32 = 1013;
// View
pub const CMD_TOGGLE_TREE: u32 = 1020;
pub const CMD_TOGGLE_DETAILS: u32 = 1021;
pub const CMD_TOGGLE_FLOAT: u32 = 1022;
pub const CMD_TOGGLE_TRAY: u32 = 1023;
pub const CMD_REFRESH: u32 = 1024;
// Download
pub const CMD_RESUME: u32 = 1030;
pub const CMD_PAUSE: u32 = 1031;
pub const CMD_RESUME_ALL: u32 = 1032;
pub const CMD_PAUSE_ALL: u32 = 1033;
pub const CMD_DELETE: u32 = 1034;
pub const CMD_REMOVE: u32 = 1035;
pub const CMD_REDOWNLOAD: u32 = 1036;
pub const CMD_OPEN_FILE: u32 = 1037;
pub const CMD_OPEN_FOLDER: u32 = 1038;
pub const CMD_PROPERTIES: u32 = 1039;
// Tools
pub const CMD_OPTIONS: u32 = 1050;
pub const CMD_LIMIT_NONE: u32 = 1051;
pub const CMD_LIMIT_128: u32 = 1052;
pub const CMD_LIMIT_256: u32 = 1053;
pub const CMD_LIMIT_512: u32 = 1054;
pub const CMD_LIMIT_1024: u32 = 1055;
pub const CMD_LIMIT_CUSTOM: u32 = 1056;
pub const CMD_ARIA2_LOG: u32 = 1057;
// Help
pub const CMD_ABOUT: u32 = 1070;
/// Internal command: bring the main window to the front (tray / floating window).
pub const CMD_SHOW_MAIN: u32 = 1080;

pub const CMD_LIMIT_128_KB: u32 = 128;
pub const CMD_LIMIT_256_KB: u32 = 256;
pub const CMD_LIMIT_512_KB: u32 = 512;
pub const CMD_LIMIT_1024_KB: u32 = 1024;

/// Command id -> KB/s preset for the speed-limit radio group (None for custom/unlimited).
pub fn limit_cmd_to_kb(cmd: u32) -> u32 {
    match cmd {
        CMD_LIMIT_128 => CMD_LIMIT_128_KB,
        CMD_LIMIT_256 => CMD_LIMIT_256_KB,
        CMD_LIMIT_512 => CMD_LIMIT_512_KB,
        CMD_LIMIT_1024 => CMD_LIMIT_1024_KB,
        _ => 0,
    }
}

/// Current limit (KB/s) -> checked menu command.
pub fn limit_kb_to_cmd(kb: u32) -> u32 {
    match kb {
        0 => CMD_LIMIT_NONE,
        CMD_LIMIT_128_KB => CMD_LIMIT_128,
        CMD_LIMIT_256_KB => CMD_LIMIT_256,
        CMD_LIMIT_512_KB => CMD_LIMIT_512,
        CMD_LIMIT_1024_KB => CMD_LIMIT_1024,
        _ => CMD_LIMIT_CUSTOM,
    }
}

// Child control IDs
pub const ID_TREE: i32 = 1001;
pub const ID_LIST: i32 = 1002;
pub const ID_DETAILS: i32 = 1003;
pub const ID_TOOLBAR: i32 = 1004;
pub const ID_STATUSBAR: i32 = 1005;
pub const ID_FLOAT: i32 = 1006;

// Custom messages
pub const WM_APP_WORKER: u32 = WM_APP + 10;
pub const WM_APP_TRAY: u32 = WM_APP + 11;
pub const WM_APP_SHOW_MAIN: u32 = WM_APP + 12;
pub const WM_APP_RUN_STARTUP: u32 = WM_APP + 13;
pub const WM_APP_TRAY_TIP: u32 = WM_APP + 14;
pub const WM_APP_FLOAT_MOVED: u32 = WM_APP + 15;
/// Items arrived asynchronously (WM_COPYDATA / WM_DROPFILES); handled outside the sender's call.
pub const WM_APP_EXTERNAL: u32 = WM_APP + 16;

// Tray icon id
pub const TRAY_ICON_ID: u32 = 1;
