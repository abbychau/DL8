//! Command handlers and higher-level UI actions for the main window.

use std::path::{Path, PathBuf};

use base64::Engine;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::Controls::{LVHITTESTINFO, LVIS_SELECTED, LVM_GETITEMCOUNT, LVM_SETITEMSTATE};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{
    apply_tray, layout_children, main_hwnd, refresh_counts, refresh_details, rebuild_list,
    rebuild_tree, select_only_row, update_menu_state, update_statusbar, update_title,
    update_toolbar_states, update_tree_counts, update_tray_tip, AppState,
};
use crate::aria2::TaskOptions;
use crate::commands::*;
use crate::dialogs::{self, AddDraft};
use crate::i18n::{t, tf};
use crate::settings::Settings;
use crate::shell;
use crate::aria2::initial_name;
use crate::task::{format_limit_kb, parse_source, SourceKind, Task, TaskStatus};
use crate::ui::tray;
use crate::util::{now_unix, tick_ms, wide};
use crate::worker::{AddRequest, Command};

// ---------------------------------------------------------------------------
// Small helpers
// ---------------------------------------------------------------------------

/// Run a modal dialog, bumping the re-entrancy guard so background events don't open another one.
fn with_modal<R>(app_ptr: *mut AppState, f: impl FnOnce(HWND, u32) -> Option<R>) -> Option<R> {
    let (owner, dpi) = {
        let app = unsafe { &mut *app_ptr };
        if app.modal_depth > 0 {
            return None;
        }
        app.modal_depth += 1;
        (app.hwnd, app.dpi)
    };
    let r = f(owner, dpi);
    let app = unsafe { &mut *app_ptr };
    app.modal_depth = app.modal_depth.saturating_sub(1);
    r
}

fn set_status(app_ptr: *mut AppState, text: String) {
    let app = unsafe { &mut *app_ptr };
    app.status_text = text;
    update_statusbar(app);
}

fn refresh_all(app: &mut AppState) {
    refresh_counts(app);
    update_tree_counts(app);
    rebuild_list(app);
    update_toolbar_states(app);
    update_menu_state(app);
    update_statusbar(app);
    update_tray_tip(app);
    update_title(app);
}

// ---------------------------------------------------------------------------
// Adding downloads
// ---------------------------------------------------------------------------

pub fn submit_drafts(app_ptr: *mut AppState, drafts: Vec<AddDraft>, start: bool) {
    let app = unsafe { &mut *app_ptr };
    if drafts.is_empty() {
        return;
    }
    let mut names: Vec<String> = Vec::new();
    for draft in drafts {
        let id = app.store.next_id;
        app.store.next_id += 1;
        let mut task = Task::new(
            id,
            draft.kind,
            draft.urls.clone(),
            draft.dir.clone(),
            draft.out.clone(),
            draft.name.clone(),
            draft.category,
            draft.options.clone(),
        );
        task.source_b64 = draft.source_b64.clone();
        task.source_file = draft.source_file.clone();
        task.status = if start { TaskStatus::Waiting } else { TaskStatus::Paused };
        names.push(task.name.clone());
        let req = AddRequest {
            id,
            kind: draft.kind,
            urls: draft.urls,
            dir: draft.dir,
            out: draft.out,
            options: draft.options,
            source_b64: draft.source_b64,
            auto_start: start,
        };
        app.pending_adds.insert(id, task);
        if !app.send(Command::Add(req)) {
            app.pending_adds.remove(&id);
            dialogs::msg_error(app.hwnd, t("無法與 aria2 背景工作執行緒通訊。"));
            return;
        }
    }
    app.status_text = tf("正在新增 {} 個下載…", &[&names.len().to_string()]);
    update_statusbar(app);
}

fn show_add_dialog_and_submit(app_ptr: *mut AppState, initial: &str) {
    let (settings, initial) = {
        let app = unsafe { &mut *app_ptr };
        (app.settings.clone(), initial.to_string())
    };
    let res = with_modal(app_ptr, |owner, dpi| {
        dialogs::show_add_download(owner, dpi, &settings, &initial)
    });
    if let Some(r) = res {
        submit_drafts(app_ptr, r.drafts, r.start);
    }
}

/// Build add drafts with default options (used for clipboard auto-add, drag-drop and CLI when
/// the "show Add dialog" option is off).
pub fn build_simple_drafts(lines: &[String], settings: &Settings) -> Result<Vec<AddDraft>, String> {
    let options = TaskOptions {
        split: Some(settings.default_split),
        max_conn: Some(settings.max_conn_per_server),
        ..Default::default()
    };
    let mut out: Vec<AddDraft> = Vec::new();
    for raw in lines {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let src = parse_source(line)?;
        match src.kind {
            SourceKind::Uri | SourceKind::Magnet => out.push(AddDraft {
                kind: src.kind,
                urls: vec![src.value.clone()],
                source_b64: String::new(),
                source_file: String::new(),
                dir: settings.default_dir.clone(),
                out: String::new(),
                name: initial_name(&src.value),
                category: None,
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
                out.push(AddDraft {
                    kind: src.kind,
                    urls: Vec::new(),
                    source_b64: b64,
                    source_file: src.value.clone(),
                    dir: settings.default_dir.clone(),
                    out: String::new(),
                    name: placeholder,
                    category: None,
                    options: options.clone(),
                });
            }
        }
    }
    Ok(out)
}

fn expand_item(entry: &str, out: &mut Vec<String>) {
    let e = entry.trim().trim_matches('"');
    if e.is_empty() {
        return;
    }
    let lower = e.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("ftp://")
        || lower.starts_with("magnet:")
    {
        out.push(e.to_string());
        return;
    }
    let p = Path::new(e);
    if !p.is_file() {
        return;
    }
    let ext = p
        .extension()
        .map(|x| x.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "torrent" | "metalink" | "meta4" => out.push(e.to_string()),
        "url" => {
            if let Ok(text) = shell::read_text_file_lossy(p) {
                for line in text.lines() {
                    let l = line.trim();
                    if l.len() > 4 && l.as_bytes()[..4].eq_ignore_ascii_case(b"url=") {
                        let u = l[4..].trim();
                        if !u.is_empty() {
                            out.push(u.to_string());
                        }
                    }
                }
            }
        }
        _ => {
            // .txt URL lists (and any small text file that clearly contains URLs)
            if let Ok(text) = shell::read_text_file_lossy(p) {
                for line in text.lines() {
                    let l = line.trim().trim_start_matches('\u{feff}').trim();
                    if l.is_empty() || l.starts_with('#') {
                        continue;
                    }
                    let ll = l.to_ascii_lowercase();
                    let is_url = ll.starts_with("http://")
                        || ll.starts_with("https://")
                        || ll.starts_with("ftp://")
                        || ll.starts_with("magnet:");
                    let is_torrent_path = matches!(
                        parse_source(l).map(|s| s.kind),
                        Ok(SourceKind::Torrent) | Ok(SourceKind::Metalink)
                    );
                    if is_url || (ext == "txt" && is_torrent_path) {
                        out.push(l.to_string());
                    }
                }
            }
        }
    }
}

/// Handle items from drag-drop, command line, a second instance (`WM_COPYDATA`) or startup:
/// URLs, magnet links, `.torrent`/`.metalink`, `.url` shortcuts and `.txt` URL lists.
pub fn handle_external_items(app_ptr: *mut AppState, items: Vec<String>) {
    let (modal, hwnd, show_dialog, settings) = {
        let app = unsafe { &mut *app_ptr };
        (
            app.modal_depth > 0,
            app.hwnd,
            app.settings.show_add_dialog,
            app.settings.clone(),
        )
    };
    let _ = hwnd;
    let mut lines: Vec<String> = Vec::new();
    for item in &items {
        expand_item(item, &mut lines);
    }
    if lines.is_empty() {
        return;
    }
    if modal {
        // A dialog is already open; do not stack another modal window on top of it.
        return;
    }
    if show_dialog {
        show_add_dialog_and_submit(app_ptr, &lines.join("\r\n"));
    } else {
        match build_simple_drafts(&lines, &settings) {
            Ok(d) => submit_drafts(app_ptr, d, true),
            Err(e) => {
                let app = unsafe { &mut *app_ptr };
                dialogs::msg_error(app.hwnd, &e);
            }
        }
    }
}

/// Burst guard for Chrome auto-add hand-offs: at most 20 requests within 10 seconds.
const CHROME_AUTO_WINDOW: std::time::Duration = std::time::Duration::from_secs(10);
const CHROME_AUTO_MAX: usize = 20;

/// Returns true and records `incoming` requests when the burst budget allows it. Old timestamps
/// outside the sliding window are dropped first.
pub(crate) fn chrome_auto_rate_ok(
    times: &mut std::collections::VecDeque<std::time::Instant>,
    now: std::time::Instant,
    incoming: usize,
) -> bool {
    while let Some(&t) = times.front() {
        if now.duration_since(t) > CHROME_AUTO_WINDOW {
            times.pop_front();
        } else {
            break;
        }
    }
    if times.len() + incoming > CHROME_AUTO_MAX {
        return false;
    }
    for _ in 0..incoming {
        times.push_back(now);
    }
    true
}

/// Items sent by the Chrome native messaging host: add and start immediately, without the Add
/// dialog, so Chrome integration behaves like a native download hand-off.
pub fn handle_external_items_auto(app_ptr: *mut AppState, items: Vec<String>) {
    let guard_enabled = unsafe { (&*app_ptr).settings.chrome_burst_guard };
    let now = std::time::Instant::now();
    if guard_enabled {
        let app = unsafe { &mut *app_ptr };
        if !chrome_auto_rate_ok(&mut app.chrome_auto_times, now, items.len()) {
            // Defence in depth against browser/extension bugs replaying old download history.
            set_status(
                app_ptr,
                t("已忽略 Chrome 送來的異常大量下載要求；請重新載入 Chrome 擴充功能。").to_string(),
            );
            return;
        }
    }
    let settings = unsafe { (&*app_ptr).settings.clone() };
    let mut lines: Vec<String> = Vec::new();
    for item in &items {
        expand_item(item, &mut lines);
    }
    if lines.is_empty() {
        return;
    }
    match build_simple_drafts(&lines, &settings) {
        Ok(d) => {
            set_status(app_ptr, t("從 Chrome 新增下載").to_string());
            submit_drafts(app_ptr, d, true);
        }
        Err(e) => {
            let app = unsafe { &mut *app_ptr };
            if app.modal_depth == 0 {
                dialogs::msg_error(app.hwnd, &e);
            } else {
                app.status_text = e;
                update_statusbar(app);
            }
        }
    }
}

/// Clipboard monitor (`WM_CLIPBOARDUPDATE`).
pub fn on_clipboard_update(app_ptr: *mut AppState) {
    let seq = shell::clipboard_sequence();
    let (hwnd, monitor, modal, auto_start, show_dialog, settings) = {
        let app = unsafe { &mut *app_ptr };
        if seq == app.clipboard_seq {
            return;
        }
        app.clipboard_seq = seq;
        (
            app.hwnd,
            app.settings.monitor_clipboard,
            app.modal_depth > 0,
            app.settings.clipboard_auto_start,
            app.settings.show_add_dialog,
            app.settings.clone(),
        )
    };
    if !monitor || modal {
        return;
    }
    let Some(text) = shell::get_clipboard_text(hwnd) else { return };
    let clip = text.trim().to_string();
    if clip.is_empty() || clip.lines().count() != 1 {
        return;
    }
    {
        let app = unsafe { &mut *app_ptr };
        if clip == app.last_clipboard_text {
            return;
        }
    }
    match parse_source(&clip) {
        Ok(p) if matches!(p.kind, SourceKind::Uri | SourceKind::Magnet) => {}
        _ => return,
    }
    {
        let app = unsafe { &mut *app_ptr };
        app.last_clipboard_text = clip.clone();
    }
    let _ = show_dialog;
    if auto_start {
        match build_simple_drafts(std::slice::from_ref(&clip), &settings) {
            Ok(d) => {
                set_status(app_ptr, t("從剪貼簿新增下載").to_string());
                submit_drafts(app_ptr, d, true);
            }
            Err(e) => set_status(app_ptr, e),
        }
    } else {
        show_add_dialog_and_submit(app_ptr, &clip);
    }
}

// ---------------------------------------------------------------------------
// Task lifecycle helpers
// ---------------------------------------------------------------------------

/// Re-add an unfinished task that aria2 does not know about (session lost / restore disabled).
pub fn try_readd(app_ptr: *mut AppState, id: u64) {
    let app = unsafe { &mut *app_ptr };
    let now = tick_ms();
    if now.saturating_sub(app.readd_at.get(&id).copied().unwrap_or(0)) < 5000 {
        return;
    }
    let req = {
        let Some(task) = app.task(id) else { return };
        if !matches!(task.status, TaskStatus::Active | TaskStatus::Waiting | TaskStatus::Paused) {
            return;
        }
        if matches!(task.source, SourceKind::Torrent | SourceKind::Metalink) && task.source_b64.is_empty() {
            let msg = t("無法重新加入 aria2：缺少 .torrent／.metalink 資料。").to_string();
            if let Some(tm) = app.task_mut(id) {
                tm.status = TaskStatus::Error;
                tm.error_code = 0;
                tm.error_detail = msg;
            }
            refresh_all(app);
            return;
        }
        AddRequest {
            id,
            kind: task.source,
            urls: task.urls.clone(),
            dir: task.dir.clone(),
            out: task.out.clone(),
            options: task.options.clone(),
            source_b64: task.source_b64.clone(),
            auto_start: task.status != TaskStatus::Paused,
        }
    };
    app.readd_at.insert(id, now);
    app.send(Command::Add(req));
}

pub fn on_task_completed(app_ptr: *mut AppState, task: &Task) {
    let app = unsafe { &mut *app_ptr };
    app.status_text = tf("下載完成：{}", &[&task.name]);
    update_statusbar(app);
    if app.settings.notify_on_complete && app.tray_added {
        tray::balloon(
            app.hwnd,
            t("下載完成"),
            &tf("{} 已完成下載。", &[&task.name]),
        );
    }
    if app.settings.open_folder_on_complete {
        let path = task.effective_path();
        if !path.is_empty() {
            let _ = shell::reveal_in_explorer(app.hwnd, Path::new(&path));
        }
    }
}

fn delete_task_files(task: &Task) {
    let mut targets: Vec<PathBuf> = Vec::new();
    let p = PathBuf::from(task.effective_path());
    if !p.as_os_str().is_empty() {
        targets.push(p.clone());
        targets.push(PathBuf::from(format!("{}.aria2", p.display())));
    }
    if !task.out.is_empty() && !task.dir.is_empty() {
        let q = Path::new(&task.dir).join(&task.out);
        targets.push(q.clone());
        targets.push(PathBuf::from(format!("{}.aria2", q.display())));
    }
    for file in targets {
        if file.is_file() {
            let _ = std::fs::remove_file(&file);
        }
    }
    // Multi-file torrent directory: only when it really sits under the task's download folder.
    if !task.bt_name.is_empty() && !task.path.is_empty() {
        let pp = Path::new(&task.path);
        if pp.is_dir() {
            let parent = pp
                .parent()
                .map(|x| x.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let dir = Path::new(&task.dir).to_string_lossy().to_ascii_lowercase();
            let dir_trim = dir.trim_end_matches(['\\', '/']);
            if task.dir.is_empty() || parent == dir_trim || parent.starts_with(&format!("{dir_trim}\\")) {
                let _ = std::fs::remove_dir_all(pp);
            }
        }
    }
}

fn remove_tasks(app_ptr: *mut AppState, ids: &[u64], erase_files: bool, status_key: &'static str) {
    let app = unsafe { &mut *app_ptr };
    let mut count = 0usize;
    let mut gids: Vec<String> = Vec::new();
    for id in ids {
        if let Some(pos) = app.store.tasks.iter().position(|t| t.id == *id) {
            let task = app.store.tasks.remove(pos);
            if !task.gid.is_empty() {
                gids.push(task.gid.clone());
            }
            if erase_files {
                delete_task_files(&task);
            }
            app.pending_adds.remove(id);
            app.readd_at.remove(id);
            count += 1;
        }
    }
    for gid in gids {
        app.send(Command::Remove { gid, purge: true });
    }
    app.selected_ids.retain(|id| !ids.contains(id));
    app.save_store();
    refresh_all(app);
    app.status_text = tf(status_key, &[&count.to_string()]);
    update_statusbar(app);
}

fn cmd_pause(app_ptr: *mut AppState) {
    let app = unsafe { &mut *app_ptr };
    let mut gids: Vec<String> = Vec::new();
    let mut count = 0usize;
    for id in app.selected_ids.clone() {
        if let Some(t) = app.task_mut(id) {
            if matches!(t.status, TaskStatus::Active | TaskStatus::Waiting) && !t.gid.is_empty() {
                gids.push(t.gid.clone());
                t.status = TaskStatus::Paused;
                t.speed = 0;
                count += 1;
            }
        }
    }
    for gid in gids {
        app.send(Command::Pause(gid));
    }
    if count > 0 {
        app.save_store();
        refresh_all(app);
        app.status_text = tf("已暫停 {} 個任務。", &[&count.to_string()]);
        update_statusbar(app);
    }
}

fn cmd_resume(app_ptr: *mut AppState) {
    enum Act {
        Resume(String),
        Retry(AddRequest),
    }
    let app = unsafe { &mut *app_ptr };
    let mut acts: Vec<Act> = Vec::new();
    let mut resumed = 0usize;
    let mut retried = 0usize;
    for id in app.selected_ids.clone() {
        let act = match app.task(id) {
            Some(t) => match t.status {
                TaskStatus::Paused => Some(Act::Resume(t.gid.clone())),
                TaskStatus::Error => {
                    let mut t2 = t.clone();
                    t2.reset_for_retry();
                    retried += 1;
                    Some(Act::Retry(AddRequest {
                        id,
                        kind: t2.source,
                        urls: t2.urls.clone(),
                        dir: t2.dir.clone(),
                        out: t2.out.clone(),
                        options: t2.options.clone(),
                        source_b64: t2.source_b64.clone(),
                        auto_start: true,
                    }))
                }
                _ => None,
            },
            None => None,
        };
        if let Some(a) = act {
            if let Some(t) = app.task_mut(id) {
                match &a {
                    Act::Resume(gid) => {
                        if !gid.is_empty() {
                            t.status = TaskStatus::Waiting;
                            t.speed = 0;
                            resumed += 1;
                        }
                    }
                    Act::Retry(_) => {
                        t.reset_for_retry();
                    }
                }
            }
            if matches!(a, Act::Resume(ref g) if g.is_empty()) {
                continue;
            }
            acts.push(a);
        }
    }
    let mut any_retry = false;
    for a in &acts {
        if matches!(a, Act::Retry(_)) {
            any_retry = true;
        }
    }
    if any_retry {
        app.send(Command::Purge);
    }
    for a in acts {
        match a {
            Act::Resume(gid) => {
                app.send(Command::Resume(gid));
            }
            Act::Retry(req) => {
                app.send(Command::Add(req));
            }
        }
    }
    if resumed + retried > 0 {
        app.save_store();
        refresh_all(app);
        if retried > 0 && resumed > 0 {
            app.status_text = tf(
                "已繼續 {} 個下載、重試 {} 個任務。",
                &[&resumed.to_string(), &retried.to_string()],
            );
        } else if retried > 0 {
            app.status_text = tf("正在重試 {} 個任務。", &[&retried.to_string()]);
        } else {
            app.status_text = tf("已繼續 {} 個下載。", &[&resumed.to_string()]);
        }
        update_statusbar(app);
    }
}

fn cmd_resume_all(app_ptr: *mut AppState) {
    let app = unsafe { &mut *app_ptr };
    let mut count = 0usize;
    for t in app.store.tasks.iter_mut() {
        if t.status == TaskStatus::Paused {
            t.status = TaskStatus::Waiting;
            t.speed = 0;
            count += 1;
        }
    }
    app.send(Command::ResumeAll);
    refresh_all(app);
    app.status_text = tf("已開始全部下載（{} 個暫停的任務）。", &[&count.to_string()]);
    update_statusbar(app);
}

fn cmd_pause_all(app_ptr: *mut AppState) {
    let app = unsafe { &mut *app_ptr };
    let mut count = 0usize;
    for t in app.store.tasks.iter_mut() {
        if matches!(t.status, TaskStatus::Active | TaskStatus::Waiting) && !t.gid.is_empty() {
            t.status = TaskStatus::Paused;
            t.speed = 0;
            count += 1;
        }
    }
    app.send(Command::PauseAll);
    refresh_all(app);
    app.status_text = tf("已暫停全部下載（{} 個任務）。", &[&count.to_string()]);
    update_statusbar(app);
}

fn cmd_delete(app_ptr: *mut AppState) {
    let sel = {
        let app = unsafe { &mut *app_ptr };
        app.selected_tasks()
    };
    if sel.is_empty() {
        return;
    }
    let erase = match with_modal(app_ptr, |owner, dpi| {
        dialogs::show_delete_confirm(owner, dpi, sel.len())
    }) {
        Some(v) => v,
        None => return,
    };
    let ids: Vec<u64> = sel.iter().map(|t| t.id).collect();
    remove_tasks(app_ptr, &ids, erase, "已刪除 {} 個任務。");
}

fn cmd_remove(app_ptr: *mut AppState) {
    let ids = {
        let app = unsafe { &mut *app_ptr };
        app.selected_ids.clone()
    };
    if ids.is_empty() {
        return;
    }
    remove_tasks(app_ptr, &ids, false, "已從清單移除 {} 個任務。");
}

fn cmd_redownload(app_ptr: *mut AppState) {
    let sel = {
        let app = unsafe { &mut *app_ptr };
        app.selected_tasks()
    };
    if sel.is_empty() {
        return;
    }
    let app = unsafe { &mut *app_ptr };
    let mut count = 0usize;
    let mut adds: Vec<AddRequest> = Vec::new();
    for t in &sel {
        if !t.gid.is_empty() {
            app.send(Command::Remove {
                gid: t.gid.clone(),
                purge: true,
            });
        }
        delete_task_files(t);
        if let Some(tt) = app.task_mut(t.id) {
            tt.reset_for_retry();
            tt.total_length = 0;
            tt.completed_length = 0;
            tt.bitfield.clear();
            tt.connections = 0;
            tt.path.clear();
            tt.num_pieces = 0;
            tt.error_code = 0;
            tt.error_message.clear();
            adds.push(AddRequest {
                id: tt.id,
                kind: tt.source,
                urls: tt.urls.clone(),
                dir: tt.dir.clone(),
                out: tt.out.clone(),
                options: tt.options.clone(),
                source_b64: tt.source_b64.clone(),
                auto_start: true,
            });
            count += 1;
        }
        app.readd_at.remove(&t.id);
    }
    app.send(Command::Purge);
    for req in adds {
        app.send(Command::Add(req));
    }
    app.save_store();
    refresh_all(app);
    app.status_text = tf("已重新開始下載 {} 個任務。", &[&count.to_string()]);
    update_statusbar(app);
}

fn open_file_for(task: &Task) -> Result<(), String> {
    let path = task.effective_path();
    if path.is_empty() || !Path::new(&path).is_file() {
        return Err(tf("找不到檔案：{}", &[&path]));
    }
    shell::shell_open(main_hwnd(), Path::new(&path))
}

fn open_folder_for(app_ptr: *mut AppState, task: &Task) {
    let app = unsafe { &mut *app_ptr };
    let path = task.effective_path();
    let mut result = if path.is_empty() {
        Err(tf("找不到資料夾或檔案：{}", &[&path]))
    } else {
        shell::reveal_in_explorer(app.hwnd, Path::new(&path))
    };
    if result.is_err() && !task.dir.is_empty() && Path::new(&task.dir).is_dir() {
        result = shell::shell_open(app.hwnd, Path::new(&task.dir));
    }
    if let Err(e) = result {
        dialogs::msg_error(app.hwnd, &e);
    }
}

fn cmd_properties(app_ptr: *mut AppState) {
    let task = {
        let app = unsafe { &mut *app_ptr };
        app.selected_ids.first().and_then(|id| app.task(*id).cloned())
    };
    let Some(task) = task else { return };
    let res = with_modal(app_ptr, |owner, dpi| {
        dialogs::show_properties(owner, dpi, &task, now_unix())
    });
    if let Some(r) = res {
        let app = unsafe { &mut *app_ptr };
        if let Some(t) = app.task_mut(task.id) {
            t.options.max_download_limit = r.limit_kb * 1024;
            t.options.split = Some(r.split);
            t.options.max_conn = Some(r.conn);
        }
        if !task.gid.is_empty() {
            app.send(Command::ChangeOption {
                gid: task.gid.clone(),
                key: "max-download-limit".into(),
                value: (r.limit_kb * 1024).to_string(),
            });
            app.send(Command::ChangeOption {
                gid: task.gid.clone(),
                key: "split".into(),
                value: r.split.to_string(),
            });
            app.send(Command::ChangeOption {
                gid: task.gid.clone(),
                key: "max-connection-per-server".into(),
                value: r.conn.to_string(),
            });
        }
        app.status_text = tf("已套用「{}」的下載選項。", &[&task.name]);
        app.save_store();
        rebuild_list(app);
        refresh_details(app);
        update_statusbar(app);
    }
}

fn cmd_copy_url(app_ptr: *mut AppState) {
    let app = unsafe { &mut *app_ptr };
    let sel = app.selected_tasks();
    let urls: Vec<String> = sel
        .iter()
        .filter_map(|t| t.urls.first().cloned())
        .filter(|u| !u.is_empty())
        .collect();
    if urls.is_empty() {
        return;
    }
    let text = urls.join("\r\n");
    match shell::set_clipboard_text(app.hwnd, &text) {
        Ok(()) => {
            app.clipboard_seq = shell::clipboard_sequence();
            app.last_clipboard_text = text.trim().to_string();
            let n = urls.len();
            app.status_text = tf("已複製 {} 個網址。", &[&n.to_string()]);
        }
        Err(e) => app.status_text = e,
    }
    update_statusbar(app);
}

fn cmd_copy_path(app_ptr: *mut AppState) {
    let app = unsafe { &mut *app_ptr };
    let sel = app.selected_tasks();
    let paths: Vec<String> = sel
        .iter()
        .map(|t| t.effective_path().replace('/', "\\"))
        .filter(|p| !p.is_empty())
        .collect();
    if paths.is_empty() {
        return;
    }
    let text = paths.join("\r\n");
    match shell::set_clipboard_text(app.hwnd, &text) {
        Ok(()) => {
            app.clipboard_seq = shell::clipboard_sequence();
            app.last_clipboard_text = text.trim().to_string();
            let n = paths.len();
            app.status_text = tf("已複製 {} 個檔案路徑。", &[&n.to_string()]);
        }
        Err(e) => app.status_text = e,
    }
    update_statusbar(app);
}

fn cmd_select_all(app_ptr: *mut AppState) {
    let app = unsafe { &mut *app_ptr };
    let list = app.list;
    let count = unsafe { SendMessageW(list, LVM_GETITEMCOUNT, None, None) }.0 as usize;
    if count == 0 {
        return;
    }
    app.rebuilding_list = true;
    for row in 0..count {
        let mut item = windows::Win32::UI::Controls::LVITEMW {
            stateMask: LVIS_SELECTED,
            state: LVIS_SELECTED,
            ..Default::default()
        };
        unsafe {
            SendMessageW(
                list,
                LVM_SETITEMSTATE,
                Some(WPARAM(row)),
                Some(LPARAM(&mut item as *mut _ as isize)),
            );
        }
    }
    app.rebuilding_list = false;
    unsafe {
        let _ = SetFocus(Some(list));
    }
    sync_selection(app);
}

fn sync_selection(app: &mut AppState) {
    crate::app::sync_selection_from_list(app);
    refresh_details(app);
    update_toolbar_states(app);
    update_menu_state(app);
}

// ---------------------------------------------------------------------------
// Speed limit
// ---------------------------------------------------------------------------

fn set_global_limit(app_ptr: *mut AppState, kb: u32) {
    let app = unsafe { &mut *app_ptr };
    app.settings.max_overall_limit_kb = kb;
    app.settings.save();
    let bytes = kb as u64 * 1024;
    app.send(Command::ChangeGlobal {
        key: "max-overall-download-limit".into(),
        value: bytes.to_string(),
    });
    app.status_text = tf("已將全域速度限制設為 {}", &[&format_limit_kb(bytes)]);
    update_statusbar(app);
    update_menu_state(app);
}

fn build_limit_menu() -> HMENU {
    unsafe {
        let m = CreatePopupMenu().unwrap_or_default();
        let mut add = |id: u32, label: &str| {
            let w = wide(label);
            let _ = AppendMenuW(m, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
        };
        add(CMD_LIMIT_NONE, t("不限"));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_LIMIT_128, "128 KB/s");
        add(CMD_LIMIT_256, "256 KB/s");
        add(CMD_LIMIT_512, "512 KB/s");
        add(CMD_LIMIT_1024, "1 MB/s");
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_LIMIT_CUSTOM, t("自訂…"));
        m
    }
}

/// Status-bar limit click: popup with the speed-limit presets at the cursor.
pub fn show_limit_popup(app_ptr: *mut AppState) {
    unsafe {
        let app = &mut *app_ptr;
        let hwnd = app.hwnd;
        let menu = build_limit_menu();
        let checked = limit_kb_to_cmd(app.settings.max_overall_limit_kb);
        let _ = CheckMenuRadioItem(menu, CMD_LIMIT_NONE, CMD_LIMIT_CUSTOM, checked, MF_BYCOMMAND.0);
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if cmd.0 != 0 {
            on_command(app_ptr, cmd.0 as u32);
        }
    }
}

// ---------------------------------------------------------------------------
// Tray icon
// ---------------------------------------------------------------------------

pub fn on_tray_event(app_ptr: *mut AppState, lparam: LPARAM) {
    // For NOTIFYICON_VERSION_4 the low word is the notification code (high word is the icon id).
    let msg = (lparam.0 & 0xFFFF) as u32;
    match msg {
        WM_LBUTTONDBLCLK | WM_LBUTTONUP => unsafe {
            let app = &mut *app_ptr;
            let _ = PostMessageW(Some(app.hwnd), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
        },
        WM_RBUTTONUP | WM_CONTEXTMENU => show_tray_menu(app_ptr),
        // Clicking the "download complete" balloon/toast (or selecting the icon with the
        // keyboard) brings DL8 back to the foreground.
        NIN_BALLOONUSERCLICK | NIN_SELECT | NIN_KEYSELECT => unsafe {
            let app = &mut *app_ptr;
            let _ = PostMessageW(Some(app.hwnd), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
        },
        _ => {}
    }
}

/// Notification codes from shellapi.h (WM_USER + N).
const NIN_SELECT: u32 = 0x0400;
const NIN_KEYSELECT: u32 = 0x0401;
const NIN_BALLOONUSERCLICK: u32 = 0x0405;

fn show_tray_menu(app_ptr: *mut AppState) {
    unsafe {
        let (hwnd, checked) = {
            let app = &*app_ptr;
            (app.hwnd, limit_kb_to_cmd(app.settings.max_overall_limit_kb))
        };
        let menu = CreatePopupMenu().unwrap_or_default();
        let mut add = |id: u32, label: &str| {
            let w = wide(label);
            let _ = AppendMenuW(menu, MF_STRING, id as usize, PCWSTR(w.as_ptr()));
        };
        add(CMD_SHOW_MAIN, t("顯示主視窗"));
        add(CMD_ADD, t("新增下載…"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_RESUME_ALL, t("全部開始"));
        add(CMD_PAUSE_ALL, t("全部暫停"));
        let sub = build_limit_menu();
        let _ = CheckMenuRadioItem(sub, CMD_LIMIT_NONE, CMD_LIMIT_CUSTOM, checked, MF_BYCOMMAND.0);
        let label = wide(t("速度限制"));
        let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, PCWSTR(label.as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_EXIT, t("結束"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let c = cmd.0 as u32;
        if c != 0 {
            if c == CMD_SHOW_MAIN {
                let _ = PostMessageW(Some(hwnd), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
            } else {
                on_command(app_ptr, c);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// List interactions
// ---------------------------------------------------------------------------

pub fn on_list_dblclick(app_ptr: *mut AppState) {
    let (task, action) = {
        let app = unsafe { &mut *app_ptr };
        let task = app.selected_ids.first().and_then(|id| app.task(*id).cloned());
        (task, app.settings.dblclick_action)
    };
    let Some(task) = task else { return };
    if task.status == TaskStatus::Complete {
        match action {
            1 => open_folder_for(app_ptr, &task),
            2 => cmd_properties(app_ptr),
            _ => {
                if let Err(e) = open_file_for(&task) {
                    let app = unsafe { &mut *app_ptr };
                    dialogs::msg_error(app.hwnd, &e);
                }
            }
        }
    } else {
        cmd_properties(app_ptr);
    }
}

pub fn on_list_rclick(app_ptr: *mut AppState, client_pt: POINT) {
    unsafe {
        let app = &mut *app_ptr;
        let list = app.list;
        let mut pt = client_pt;
        let _ = ScreenToClient(list, &mut pt);
        let mut hit = LVHITTESTINFO {
            pt,
            ..Default::default()
        };
        // LVM_HITTEST = LVM_FIRST + 18
        SendMessageW(list, 0x1012, None, Some(LPARAM(&mut hit as *mut LVHITTESTINFO as isize)));
        let row = hit.iItem;
        if row >= 0 {
            if let Some(id) = app.lv_rows.get(row as usize).copied() {
                if !app.selected_ids.contains(&id) {
                    select_only_row(app, row as usize);
                }
            }
        }
        let mut sp = POINT::default();
        let _ = GetCursorPos(&mut sp);
        show_list_context_menu(app_ptr, sp.x, sp.y);
    }
}

fn show_list_context_menu(app_ptr: *mut AppState, x: i32, y: i32) {
    unsafe {
        let (hwnd, can_resume, can_pause, can_open_file, any, single) = {
            let app = &mut *app_ptr;
            let sel = app.selected_tasks();
            let any = !sel.is_empty();
            let can_resume = sel
                .iter()
                .any(|t| matches!(t.status, TaskStatus::Paused | TaskStatus::Error));
            let can_pause = sel
                .iter()
                .any(|t| matches!(t.status, TaskStatus::Active | TaskStatus::Waiting) && !t.gid.is_empty());
            let can_open_file = sel.iter().any(|t| t.status == TaskStatus::Complete);
            (app.hwnd, can_resume, can_pause, can_open_file, any, sel.len() == 1)
        };
        let menu = CreatePopupMenu().unwrap_or_default();
        let mut add = |id: u32, key: &'static str, enabled: bool| {
            let w = wide(t(key));
            let flags = MF_STRING | if enabled { MF_ENABLED } else { MF_GRAYED };
            let _ = AppendMenuW(menu, flags, id as usize, PCWSTR(w.as_ptr()));
        };
        add(CMD_RESUME, "開始／繼續", can_resume);
        add(CMD_PAUSE, "暫停", can_pause);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_DELETE, "刪除…", any);
        add(CMD_REMOVE, "從清單移除", any);
        add(CMD_REDOWNLOAD, "重新下載", any);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_OPEN_FILE, "開啟檔案", can_open_file);
        add(CMD_OPEN_FOLDER, "開啟資料夾", any);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        add(CMD_COPY_URL, "複製網址", any);
        add(CMD_COPY_PATH, "複製檔案路徑", any);
        add(CMD_PROPERTIES, "內容", single);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_LEFTALIGN | TPM_TOPALIGN,
            x,
            y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        if cmd.0 != 0 {
            on_command(app_ptr, cmd.0 as u32);
        }
    }
}

// ---------------------------------------------------------------------------
// Command dispatch
// ---------------------------------------------------------------------------

pub fn on_command(app_ptr: *mut AppState, cmd: u32) {
    match cmd {
        CMD_ADD => show_add_dialog_and_submit(app_ptr, ""),
        CMD_ADD_CLIPBOARD | CMD_PASTE_ADD => {
            let (hwnd, text) = {
                let app = unsafe { &mut *app_ptr };
                (app.hwnd, shell::get_clipboard_text(app.hwnd).unwrap_or_default())
            };
            let text = text.trim().to_string();
            if text.is_empty() {
                dialogs::msg_info(hwnd, t("剪貼簿中沒有網址。"));
                return;
            }
            {
                let app = unsafe { &mut *app_ptr };
                app.clipboard_seq = shell::clipboard_sequence();
                app.last_clipboard_text = text.clone();
            }
            show_add_dialog_and_submit(app_ptr, &text);
        }
        CMD_IMPORT_URLS => {
            let (hwnd, start) = {
                let app = unsafe { &mut *app_ptr };
                (app.hwnd, app.settings.default_dir.clone())
            };
            let picked = with_modal(app_ptr, |owner, _dpi| {
                shell::pick_file(
                    owner,
                    t("匯入 URL 清單文字檔"),
                    t("文字檔 (*.txt)"),
                    "*.txt",
                    if start.is_empty() { None } else { Some(Path::new(&start)) },
                )
            });
            let Some(path) = picked else { return };
            match shell::read_text_file_lossy(&path) {
                Ok(text) => {
                    let show_dialog = unsafe { (&*app_ptr).settings.show_add_dialog };
                    if show_dialog {
                        show_add_dialog_and_submit(app_ptr, text.trim());
                    } else {
                        let settings = unsafe { (&*app_ptr).settings.clone() };
                        match build_simple_drafts(&text.lines().map(|l| l.to_string()).collect::<Vec<_>>(), &settings) {
                            Ok(d) => submit_drafts(app_ptr, d, true),
                            Err(e) => dialogs::msg_error(hwnd, &e),
                        }
                    }
                }
                Err(e) => dialogs::msg_error(hwnd, &e),
            }
        }
        CMD_EXIT => unsafe {
            let app = &mut *app_ptr;
            app.exiting = true;
            let _ = PostMessageW(Some(app.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        },
        CMD_SELECT_ALL => cmd_select_all(app_ptr),
        CMD_COPY_URL => cmd_copy_url(app_ptr),
        CMD_COPY_PATH => cmd_copy_path(app_ptr),
        CMD_TOGGLE_TREE => {
            let app = unsafe { &mut *app_ptr };
            app.settings.show_tree = !app.settings.show_tree;
            app.settings.save();
            layout_children(app);
            update_menu_state(app);
        }
        CMD_TOGGLE_DETAILS => {
            let app = unsafe { &mut *app_ptr };
            app.settings.show_details = !app.settings.show_details;
            app.settings.save();
            layout_children(app);
            refresh_details(app);
            update_menu_state(app);
        }
        CMD_TOGGLE_FLOAT => {
            let app = unsafe { &mut *app_ptr };
            app.settings.show_float = !app.settings.show_float;
            app.settings.save();
            crate::app::apply_float(app);
            update_menu_state(app);
        }
        CMD_TOGGLE_TRAY => {
            let app = unsafe { &mut *app_ptr };
            app.settings.show_tray_icon = !app.settings.show_tray_icon;
            app.settings.save();
            apply_tray(app);
            update_menu_state(app);
        }
        CMD_REFRESH => {
            let app = unsafe { &mut *app_ptr };
            rebuild_tree(app);
            refresh_counts(app);
            rebuild_list(app);
            refresh_details(app);
            update_toolbar_states(app);
            update_menu_state(app);
            update_statusbar(app);
            update_tray_tip(app);
        }
        CMD_RESUME => cmd_resume(app_ptr),
        CMD_PAUSE => cmd_pause(app_ptr),
        CMD_RESUME_ALL => cmd_resume_all(app_ptr),
        CMD_PAUSE_ALL => cmd_pause_all(app_ptr),
        CMD_DELETE => cmd_delete(app_ptr),
        CMD_REMOVE => cmd_remove(app_ptr),
        CMD_REDOWNLOAD => cmd_redownload(app_ptr),
        CMD_OPEN_FILE => {
            let task = unsafe { &mut *app_ptr }
                .selected_tasks()
                .into_iter()
                .find(|t| t.status == TaskStatus::Complete);
            if let Some(task) = task {
                if let Err(e) = open_file_for(&task) {
                    let app = unsafe { &mut *app_ptr };
                    dialogs::msg_error(app.hwnd, &e);
                }
            }
        }
        CMD_OPEN_FOLDER => {
            let task = unsafe { &*app_ptr }.selected_tasks().into_iter().next();
            if let Some(task) = task {
                open_folder_for(app_ptr, &task);
            }
        }
        CMD_PROPERTIES => cmd_properties(app_ptr),
        CMD_OPTIONS => {
            let current = unsafe { (&*app_ptr).settings.clone() };
            let _ = with_modal(app_ptr, |owner, dpi| {
                dialogs::show_options(owner, dpi, &current)
            });
        }
        CMD_LIMIT_NONE => set_global_limit(app_ptr, 0),
        CMD_LIMIT_128 | CMD_LIMIT_256 | CMD_LIMIT_512 | CMD_LIMIT_1024 => {
            set_global_limit(app_ptr, limit_cmd_to_kb(cmd));
        }
        CMD_LIMIT_CUSTOM => {
            let cur = unsafe { (&*app_ptr).settings.max_overall_limit_kb };
            let res = with_modal(app_ptr, |owner, dpi| {
                dialogs::show_speed_limit(owner, dpi, cur)
            });
            if let Some(kb) = res {
                set_global_limit(app_ptr, kb);
            }
        }
        CMD_ARIA2_LOG => {
            let (path, hwnd) = unsafe {
                let app = &mut *app_ptr;
                (crate::task::log_file(), app.hwnd)
            };
            let text = match std::fs::read(&path) {
                Ok(bytes) => {
                    let start = bytes.len().saturating_sub(64 * 1024);
                    String::from_utf8_lossy(&bytes[start..]).into_owned()
                }
                Err(_) => t("目前沒有 aria2 日誌。").to_string(),
            };
            let _ = hwnd;
            let _ = with_modal(app_ptr, |owner, dpi| {
                dialogs::show_text_viewer(owner, dpi, t("aria2 日誌"), &text, &path);
                None::<()>
            });
        }
        CMD_ABOUT => {
            let _ = with_modal(app_ptr, |owner, dpi| {
                dialogs::show_about(owner, dpi);
                None::<()>
            });
        }
        CMD_SHOW_MAIN => unsafe {
            let app = &mut *app_ptr;
            let _ = PostMessageW(Some(app.hwnd), WM_APP_SHOW_MAIN, WPARAM(0), LPARAM(0));
        },
        _ => {}
    }
}


#[cfg(test)]
mod tests {
    use super::chrome_auto_rate_ok;
    use std::collections::VecDeque;
    use std::time::{Duration, Instant};

    #[test]
    fn chrome_auto_burst_guard_limits_and_recovers() {
        let mut q = VecDeque::new();
        let t0 = Instant::now();
        assert!(chrome_auto_rate_ok(&mut q, t0, 20));
        assert!(!chrome_auto_rate_ok(&mut q, t0, 1));
        // Still blocked within the 10 s window.
        assert!(!chrome_auto_rate_ok(&mut q, t0 + Duration::from_secs(9), 1));
        // After the window has elapsed the budget is available again.
        let later = t0 + Duration::from_secs(11);
        assert!(chrome_auto_rate_ok(&mut q, later, 1));
        assert!(chrome_auto_rate_ok(&mut q, later, 19));
        assert!(!chrome_auto_rate_ok(&mut q, later, 1));
        assert_eq!(q.len(), 20);
    }
}
