//! Task model, classification, formatting, validation, persistence and snapshot reconciliation.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::aria2::{
    describe_error, initial_name, Aria2Status, GlobalStat, TaskOptions,
};
use crate::i18n::{t, tf};
use crate::util::now_unix;

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

/// Human readable byte size using binary multiples (B / KB / MB / GB).
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b < KB {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

/// Size for the list, where 0 means "not known yet".
pub fn format_size_known(bytes: u64) -> String {
    if bytes == 0 {
        "—".to_string()
    } else {
        format_size(bytes)
    }
}

/// Download speed in bytes/second, e.g. `1.5 MB/s`.
pub fn format_speed(bps: u64) -> String {
    if bps == 0 {
        "0 B/s".to_string()
    } else {
        format!("{}/s", format_size(bps))
    }
}

/// Remaining time as `h:mm:ss`; `None` renders as an em dash.
pub fn format_eta(seconds: Option<u64>) -> String {
    match seconds {
        None => "—".to_string(),
        Some(s) => {
            let h = s / 3600;
            let m = (s % 3600) / 60;
            let sec = s % 60;
            format!("{h}:{m:02}:{sec:02}")
        }
    }
}

/// ETA in seconds from remaining bytes and current speed (None when speed is 0).
pub fn eta_seconds(remaining: u64, speed: u64) -> Option<u64> {
    if speed == 0 {
        None
    } else {
        Some((remaining + speed - 1) / speed)
    }
}

/// Local wall-clock timestamp for list display.
pub fn format_unix_time(ts: i64) -> String {
    if ts <= 0 {
        return String::new();
    }
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(ts, 0) {
        chrono::LocalResult::Single(dt) => dt.format("%Y-%m-%d %H:%M:%S").to_string(),
        _ => String::new(),
    }
}

/// `KB/s` text for a limit value in bytes/second; 0 = unlimited.
pub fn format_limit_kb(bytes_per_sec: u64) -> String {
    if bytes_per_sec == 0 {
        t("不限").to_string()
    } else {
        let kb = (bytes_per_sec as f64) / 1024.0;
        if kb >= 1024.0 {
            format!("{:.2} MB/s", kb / 1024.0)
        } else if (kb.fract()).abs() < 0.05 {
            format!("{} KB/s", kb.round() as u64)
        } else {
            format!("{:.1} KB/s", kb)
        }
    }
}

// ---------------------------------------------------------------------------
// Categories
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Category {
    Video,
    Music,
    Image,
    Document,
    Archive,
    Software,
    Other,
}

pub const ALL_CATEGORIES: [Category; 7] = [
    Category::Video,
    Category::Music,
    Category::Image,
    Category::Document,
    Category::Archive,
    Category::Software,
    Category::Other,
];

impl Category {
    /// Traditional Chinese name doubles as the localisation key and persisted label.
    pub fn key(self) -> &'static str {
        match self {
            Category::Video => "影片",
            Category::Music => "音樂",
            Category::Image => "圖片",
            Category::Document => "文件",
            Category::Archive => "壓縮檔",
            Category::Software => "軟體",
            Category::Other => "其他",
        }
    }
    pub fn label(self) -> String {
        t(self.key()).to_string()
    }
    pub fn code(self) -> u8 {
        match self {
            Category::Video => 0,
            Category::Music => 1,
            Category::Image => 2,
            Category::Document => 3,
            Category::Archive => 4,
            Category::Software => 5,
            Category::Other => 6,
        }
    }
    pub fn from_code(c: u8) -> Category {
        match c {
            0 => Category::Video,
            1 => Category::Music,
            2 => Category::Image,
            3 => Category::Document,
            4 => Category::Archive,
            5 => Category::Software,
            _ => Category::Other,
        }
    }
}

const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts", "mpg", "mpeg"];
const MUSIC_EXTS: &[&str] = &["mp3", "flac", "wav", "aac", "ogg", "m4a", "wma", "opus"];
const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "webp", "svg", "tif", "tiff"];
const DOCUMENT_EXTS: &[&str] = &[
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "epub", "mobi", "rtf", "csv",
];
const ARCHIVE_EXTS: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "lz4", "iso", "cab",
];
const SOFTWARE_EXTS: &[&str] = &["exe", "msi", "msix", "apk", "appx", "deb", "rpm"];

/// Classify by file extension (case-insensitive).
pub fn classify_name(name: &str) -> Category {
    let trimmed = name.trim().trim_end_matches(['.', ' ']);
    let ext = match trimmed.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext.to_ascii_lowercase(),
        _ => return Category::Other,
    };
    let has = |list: &[&str]| list.iter().any(|e| *e == ext);
    if has(VIDEO_EXTS) {
        Category::Video
    } else if has(MUSIC_EXTS) {
        Category::Music
    } else if has(IMAGE_EXTS) {
        Category::Image
    } else if has(DOCUMENT_EXTS) {
        Category::Document
    } else if has(ARCHIVE_EXTS) {
        Category::Archive
    } else if has(SOFTWARE_EXTS) {
        Category::Software
    } else {
        Category::Other
    }
}

/// Effective category: an explicit user choice wins, otherwise auto-classify.
pub fn effective_category(name_override: Option<Category>, name: &str) -> Category {
    name_override.unwrap_or_else(|| classify_name(name))
}

// ---------------------------------------------------------------------------
// Status & source kinds
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum TaskStatus {
    Active,
    Waiting,
    Paused,
    Error,
    Complete,
    Removed,
}

pub const ALL_STATUSES: [TaskStatus; 6] = [
    TaskStatus::Active,
    TaskStatus::Waiting,
    TaskStatus::Paused,
    TaskStatus::Error,
    TaskStatus::Complete,
    TaskStatus::Removed,
];

impl TaskStatus {
    pub fn key(self) -> &'static str {
        match self {
            TaskStatus::Active => "下載中",
            TaskStatus::Waiting => "等待中",
            TaskStatus::Paused => "已暫停",
            TaskStatus::Error => "錯誤",
            TaskStatus::Complete => "已完成",
            TaskStatus::Removed => "已移除",
        }
    }
    pub fn label(self) -> String {
        t(self.key()).to_string()
    }
    pub fn from_aria2(s: &str) -> TaskStatus {
        match s {
            "active" => TaskStatus::Active,
            "waiting" => TaskStatus::Waiting,
            "paused" => TaskStatus::Paused,
            "error" => TaskStatus::Error,
            "complete" => TaskStatus::Complete,
            "removed" => TaskStatus::Removed,
            _ => TaskStatus::Waiting,
        }
    }
    pub fn is_unfinished(self) -> bool {
        matches!(
            self,
            TaskStatus::Active | TaskStatus::Waiting | TaskStatus::Paused | TaskStatus::Error
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum SourceKind {
    Uri,
    Magnet,
    Torrent,
    Metalink,
}

impl Default for SourceKind {
    fn default() -> Self {
        SourceKind::Uri
    }
}

// ---------------------------------------------------------------------------
// Input validation
// ---------------------------------------------------------------------------

/// A parsed source line from the Add dialog / clipboard / command line / drag-drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSource {
    pub kind: SourceKind,
    /// The URL / magnet / local file path as entered.
    pub value: String,
}

/// Validate one source line. Returns a localised error explaining what is wrong.
pub fn parse_source(line: &str) -> Result<ParsedSource, String> {
    let s = line.trim().trim_matches('"');
    if s.is_empty() {
        return Err(t("請輸入網址。").to_string());
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ftp://") {
        let rest = s.split_once("://").map(|(_, r)| r).unwrap_or("");
        if rest.is_empty() || rest.starts_with('/') {
            return Err(tf("網址無效：{}", &[s]));
        }
        return Ok(ParsedSource {
            kind: SourceKind::Uri,
            value: s.to_string(),
        });
    }
    if lower.starts_with("magnet:?") {
        if !lower.contains("xt=") {
            return Err(tf("Magnet 連結無效：{}", &[s]));
        }
        return Ok(ParsedSource {
            kind: SourceKind::Magnet,
            value: s.to_string(),
        });
    }
    // Local files
    let path = Path::new(s);
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "torrent" || ext == "metalink" || ext == "meta4" {
        if !path.is_file() {
            return Err(tf("找不到檔案：{}", &[s]));
        }
        return Ok(ParsedSource {
            kind: if ext == "torrent" {
                SourceKind::Torrent
            } else {
                SourceKind::Metalink
            },
            value: s.to_string(),
        });
    }
    if lower.contains("://") {
        return Err(tf("不支援的網址類型：{}", &[s]));
    }
    Err(tf("輸入無效（僅支援 http、https、ftp、magnet 或 .torrent／.metalink 檔案）：{}", &[s]))
}

/// Split a multiline edit / text file into sources. Empty lines are ignored; the error is the
/// first invalid line.
pub fn parse_source_lines(text: &str) -> Result<Vec<ParsedSource>, String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // Tolerate UTF-8 BOM and comments in URL list files.
        let line = line.trim_start_matches('\u{feff}');
        if line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        out.push(parse_source(line)?);
    }
    if out.is_empty() {
        return Err(t("請輸入網址。").to_string());
    }
    Ok(out)
}

/// Validate a numeric setting in `[lo, hi]`.
pub fn validate_range(value: &str, lo: i64, hi: i64, name: &str) -> Result<i64, String> {
    let v: i64 = value
        .trim()
        .parse()
        .map_err(|_| tf("「{}」必須是 {} 到 {} 之間的整數。", &[name, &lo.to_string(), &hi.to_string()]))?;
    if v < lo || v > hi {
        return Err(tf("「{}」必須是 {} 到 {} 之間的整數。", &[name, &lo.to_string(), &hi.to_string()]));
    }
    Ok(v)
}

/// Validate a checksum value for the chosen algorithm ("", "sha-256", "sha-1", "md5").
pub fn build_checksum(algo: &str, value: &str) -> Result<String, String> {
    let value = value.trim();
    if algo.is_empty() || algo == "none" {
        return Ok(String::new());
    }
    let expected_len = match algo {
        "sha-256" => 64,
        "sha-1" => 40,
        "md5" => 32,
        _ => return Err(t("不支援的校驗類型。").to_string()),
    };
    if value.is_empty() {
        return Err(t("請輸入校驗值。").to_string());
    }
    if value.len() != expected_len || !value.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(tf("校驗值必須是 {} 位十六進位字元。", &[&expected_len.to_string()]));
    }
    Ok(format!("{algo}={}", value.to_ascii_lowercase()))
}

// ---------------------------------------------------------------------------
// Task
// ---------------------------------------------------------------------------

fn default_one<T>(v: T) -> T {
    v
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    #[serde(default)]
    pub gid: String,
    /// GID of the magnet/torrent metadata container that resolves to `gid` via `followedBy`.
    #[serde(default)]
    pub meta_gid: Option<String>,
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub source: SourceKind,
    /// Original local `.torrent` / `.metalink` path (informational).
    #[serde(default)]
    pub source_file: String,
    /// Base64 contents of the `.torrent` / `.metalink` for re-adding after a restart.
    #[serde(default)]
    pub source_b64: String,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub out: String,
    #[serde(default)]
    pub name: String,
    /// User's explicit category; `None` = automatic by file extension.
    #[serde(default)]
    pub category: Option<Category>,
    #[serde(default = "default_status")]
    pub status: TaskStatus,
    #[serde(default)]
    pub total_length: u64,
    #[serde(default)]
    pub completed_length: u64,
    #[serde(default)]
    pub speed: u64,
    #[serde(default)]
    pub connections: u32,
    #[serde(default)]
    pub num_pieces: u32,
    #[serde(default)]
    pub piece_length: u64,
    #[serde(default)]
    pub bitfield: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub error_code: u32,
    #[serde(default)]
    pub error_message: String,
    #[serde(default = "now_unix")]
    pub added_at: i64,
    #[serde(default)]
    pub completed_at: i64,
    #[serde(default)]
    pub options: TaskOptions,
    #[serde(default)]
    pub info_hash: String,
    #[serde(default)]
    pub bt_name: String,
    /// True once aria2 has reported this GID in a snapshot (used for re-adding lost tasks).
    #[serde(default)]
    pub synced: bool,
    /// Set when the task has been added to aria2 and the first snapshot confirmed it.
    #[serde(default)]
    pub error_detail: String,
}

fn default_status() -> TaskStatus {
    TaskStatus::Waiting
}

impl Task {
    pub fn new(
        id: u64,
        kind: SourceKind,
        urls: Vec<String>,
        dir: String,
        out: String,
        name: String,
        category: Option<Category>,
        options: TaskOptions,
    ) -> Task {
        let name = if name.trim().is_empty() {
            urls.first().map(|u| initial_name(u)).unwrap_or_default()
        } else {
            name.trim().to_string()
        };
        Task {
            id,
            gid: String::new(),
            meta_gid: None,
            urls,
            source: kind,
            source_file: String::new(),
            source_b64: String::new(),
            dir,
            out,
            name,
            category,
            status: TaskStatus::Waiting,
            total_length: 0,
            completed_length: 0,
            speed: 0,
            connections: 0,
            num_pieces: 0,
            piece_length: 0,
            bitfield: String::new(),
            path: String::new(),
            error_code: 0,
            error_message: String::new(),
            added_at: now_unix(),
            completed_at: 0,
            options,
            info_hash: String::new(),
            bt_name: String::new(),
            synced: false,
            error_detail: String::new(),
        }
    }

    pub fn category(&self) -> Category {
        effective_category(self.category, &self.name)
    }

    pub fn progress(&self) -> f64 {
        if self.total_length == 0 {
            0.0
        } else {
            (self.completed_length as f64 / self.total_length as f64).clamp(0.0, 1.0)
        }
    }

    pub fn eta(&self) -> Option<u64> {
        if self.status == TaskStatus::Active && self.total_length > self.completed_length {
            eta_seconds(self.total_length - self.completed_length, self.speed)
        } else if self.status == TaskStatus::Complete {
            Some(0)
        } else {
            None
        }
    }

    /// Average download speed in bytes/second over the task's lifetime (0 when unknown).
    pub fn average_speed(&self, now: i64) -> u64 {
        let end = if self.completed_at > 0 { self.completed_at } else { now };
        let elapsed = end - self.added_at;
        if elapsed <= 0 || self.completed_length == 0 {
            return 0;
        }
        (self.completed_length as i64 / elapsed).max(0) as u64
    }

    /// Localised error text for display (empty unless the task failed).
    pub fn error_text(&self) -> String {
        if self.status == TaskStatus::Error {
            let base = describe_error(self.error_code, &self.error_message);
            if !self.error_detail.is_empty() && self.error_code == 0 {
                self.error_detail.clone()
            } else {
                base
            }
        } else {
            String::new()
        }
    }

    /// Localised one-line status text (adds error text for failed tasks).
    pub fn status_text(&self) -> String {
        match self.status {
            TaskStatus::Error => {
                let e = self.error_text();
                if e.is_empty() {
                    t("錯誤").to_string()
                } else {
                    format!("{}: {}", t("錯誤"), e)
                }
            }
            other => other.label(),
        }
    }

    /// Directory that holds this task's output (dir field, falling back to path's parent).
    pub fn effective_dir(&self) -> String {
        if !self.dir.trim().is_empty() {
            return self.dir.clone();
        }
        Path::new(&self.path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    /// Path to reveal in Explorer (`/select,`) or open.
    pub fn effective_path(&self) -> String {
        if !self.path.is_empty() {
            return self.path.clone();
        }
        let dir = self.effective_dir();
        let file = if !self.out.is_empty() { self.out.clone() } else { self.name.clone() };
        if dir.is_empty() {
            file
        } else {
            Path::new(&dir).join(file).to_string_lossy().into_owned()
        }
    }

    pub fn is_complete(&self) -> bool {
        self.status == TaskStatus::Complete
    }

    /// Apply an aria2 status object to this task.
    pub fn apply_status(&mut self, st: &Aria2Status) {
        if !st.gid.is_empty() && st.gid != self.gid && !st.followed_by_marker() {
            self.gid = st.gid.clone();
        }
        let new_status = if st.status == "active"
            && st.seeder.as_deref() == Some("true")
            && st.total() > 0
            && st.completed() >= st.total()
        {
            // A BitTorrent download that finished and is now seeding counts as completed.
            TaskStatus::Complete
        } else {
            TaskStatus::from_aria2(&st.status)
        };
        let prev_status = self.status;
        // A completed task never regresses because aria2 reports a stale intermediate state.
        if !(prev_status == TaskStatus::Complete && new_status != TaskStatus::Complete && new_status != TaskStatus::Removed) {
            self.status = new_status;
        }
        self.synced = true;
        self.total_length = st.total();
        self.completed_length = st.completed();
        self.speed = if self.status == TaskStatus::Active { st.speed() } else { 0 };
        self.connections = st.connections();
        self.num_pieces = st.pieces();
        self.piece_length = st.piece_len();
        if let Some(bf) = &st.bitfield {
            self.bitfield = bf.clone();
        }
        self.error_code = st.error_code();
        self.error_message = st.error_message.clone().unwrap_or_default();
        if self.status != TaskStatus::Error {
            self.error_detail.clear();
        }
        if let Some(ih) = &st.info_hash {
            if !ih.is_empty() {
                self.info_hash = ih.clone();
            }
        }
        let bname = st.bt_name();
        if !bname.is_empty() {
            self.bt_name = bname.clone();
        }
        let display = st.display_path();
        if !display.is_empty() && !is_metadata_placeholder(&display) {
            if st.files.len() > 1 {
                if !self.bt_name.is_empty() && st.dir.as_deref().map_or(false, |d| !d.is_empty()) {
                    self.path = Path::new(st.dir.as_deref().unwrap_or(""))
                        .join(&self.bt_name)
                        .to_string_lossy()
                        .into_owned();
                } else {
                    self.path = display.clone();
                }
            } else {
                self.path = display.clone();
            }
        }
        // Name resolution: torrent name > single file name > keep existing nice name.
        let new_name = if !self.bt_name.is_empty() {
            Some(self.bt_name.clone())
        } else if st.files.len() <= 1 && !display.is_empty() && !is_metadata_placeholder(&display) {
            Some(file_name_of(&display))
        } else {
            None
        };
        if let Some(n) = new_name {
            if !n.is_empty() && (self.name.is_empty() || is_metadata_placeholder(&self.name) || self.name != n) {
                self.name = n;
            }
        }
        if self.status == TaskStatus::Complete && self.completed_at == 0 {
            self.completed_at = now_unix();
        }
        if self.status != TaskStatus::Complete {
            self.completed_at = 0;
        }
        if self.status != TaskStatus::Active {
            self.speed = 0;
        }
    }

    /// Reset transient display fields when re-adding for a retry.
    pub fn reset_for_retry(&mut self) {
        self.status = TaskStatus::Waiting;
        self.speed = 0;
        self.error_code = 0;
        self.error_message.clear();
        self.error_detail.clear();
        self.completed_at = 0;
        self.synced = false;
        self.meta_gid = None;
        self.gid.clear();
    }
}

impl Aria2Status {
    /// Helper: true when this status is a metadata container that has been followed.
    fn followed_by_marker(&self) -> bool {
        !self.followed_by.is_empty()
    }
}

fn is_metadata_placeholder(name: &str) -> bool {
    let n = name.trim();
    n.starts_with("[METADATA]") || n.is_empty()
}

pub fn file_name_of(path: &str) -> String {
    let p = path.trim_end_matches(['/', '\\']);
    p.rsplit(['/', '\\']).next().unwrap_or("").to_string()
}

fn same_path(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() {
        return false;
    }
    let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase();
    norm(a) == norm(b)
}

// ---------------------------------------------------------------------------
// Snapshot reconciliation
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub active: Vec<Aria2Status>,
    pub waiting: Vec<Aria2Status>,
    pub stopped: Vec<Aria2Status>,
    pub stat: GlobalStat,
}

impl Snapshot {
    pub fn all(&self) -> impl Iterator<Item = &Aria2Status> {
        self.active
            .iter()
            .chain(self.waiting.iter())
            .chain(self.stopped.iter())
    }
}

#[derive(Clone, Debug, Default)]
pub struct ReconcileReport {
    pub changed: bool,
    /// Tasks that just transitioned to Complete in this snapshot.
    pub completed: Vec<u64>,
    /// Unfinished tasks that aria2 does not know about and that should be re-added.
    pub missing: Vec<u64>,
    /// New tasks created from unknown aria2 downloads.
    pub created: Vec<u64>,
}

/// Merge an aria2 snapshot into the task list.
///
/// * `followedBy` metadata GIDs are remapped to the real download GID (keeping the task).
/// * Unfinished tasks are matched by GID first, then by URL / path / out name.
/// * Downloads aria2 knows but the task list does not are imported as new tasks.
/// * Unfinished tasks absent from the snapshot are reported in `missing`.
pub fn apply_snapshot(tasks: &mut Vec<Task>, snap: &Snapshot, next_id: &mut u64) -> ReconcileReport {
    let mut report = ReconcileReport::default();
    let all: Vec<&Aria2Status> = snap.all().collect();

    // 1) Resolve followedBy: a task whose gid/meta_gid is the metadata container follows it.
    for st in &all {
        if st.followed_by.is_empty() {
            continue;
        }
        let Some(target) = st.followed_by.last().cloned() else { continue };
        for task in tasks.iter_mut() {
            let is_meta_task = task.gid == st.gid
                || task.meta_gid.as_deref() == Some(st.gid.as_str())
                || task.gid == target;
            if is_meta_task {
                if task.gid != target {
                    task.gid = target.clone();
                    report.changed = true;
                }
                if task.meta_gid.as_deref() != Some(st.gid.as_str()) {
                    task.meta_gid = Some(st.gid.clone());
                    report.changed = true;
                }
            }
        }
    }

    let eligible = |st: &Aria2Status| {
        st.followed_by.is_empty() && st.belongs_to.as_deref().map_or(true, |b| b.is_empty())
    };

    let mut used = vec![false; all.len()];
    let mut mapped: Vec<Option<usize>> = vec![None; tasks.len()];

    // 2a) Match by GID (or metadata GID).
    for (ti, task) in tasks.iter().enumerate() {
        if task.gid.is_empty() && task.meta_gid.is_none() {
            continue;
        }
        if let Some(si) = all.iter().position(|st| {
            eligible(st)
                && (st.gid == task.gid || task.meta_gid.as_deref() == Some(st.gid.as_str()))
        }) {
            mapped[ti] = Some(si);
            used[si] = true;
        }
    }

    // 2b) Match remaining unfinished tasks by URL, path or out name.
    for (ti, task) in tasks.iter().enumerate() {
        if mapped[ti].is_some() || task.status == TaskStatus::Complete || task.status == TaskStatus::Removed {
            continue;
        }
        let mut found: Option<usize> = None;
        for (si, st) in all.iter().enumerate() {
            if used[si] || !eligible(st) {
                continue;
            }
            let uri = st.first_uri().unwrap_or_default();
            let url_hit = !uri.is_empty() && task.urls.iter().any(|u| u == &uri || urls_same_kind(u, &uri));
            let path_hit = same_path(&st.display_path(), &task.path);
            let out_hit = {
                let f = st.primary_file().map(|f| file_name_of(&f.path)).unwrap_or_default();
                !task.out.is_empty() && !f.is_empty() && f.eq_ignore_ascii_case(&task.out)
                    && (task.path.is_empty() || same_path(&st.display_path(), &task.path) || task.dir.is_empty() || same_path(st.dir.as_deref().unwrap_or(""), &task.dir))
            };
            if url_hit || path_hit || out_hit {
                found = Some(si);
                break;
            }
        }
        if let Some(si) = found {
            mapped[ti] = Some(si);
            used[si] = true;
        }
    }

    // Sync GIDs of tasks matched by URL/path (their aria2 GID may differ after a restart).
    for ti in 0..tasks.len() {
        if let Some(si) = mapped[ti] {
            let new_gid = all[si].gid.clone();
            if !new_gid.is_empty() && tasks[ti].gid != new_gid {
                tasks[ti].gid = new_gid;
                report.changed = true;
            }
        }
    }

    // 2c) Apply mapped statuses.
    for (ti, task) in tasks.iter_mut().enumerate() {
        let prev_status = task.status;
        let prev_name = task.name.clone();
        let prev_gid = task.gid.clone();
        if let Some(si) = mapped[ti] {
            let st = all[si];
            if !st.followed_by.is_empty() {
                // Metadata container status (no real target yet): keep current state.
                continue;
            }
            task.apply_status(st);
            if task.status != prev_status || task.name != prev_name || task.gid != prev_gid {
                report.changed = true;
            }
            if task.status == TaskStatus::Complete && prev_status != TaskStatus::Complete {
                report.completed.push(task.id);
            }
        } else if matches!(
            prev_status,
            TaskStatus::Active | TaskStatus::Waiting | TaskStatus::Paused
        ) {
            report.missing.push(task.id);
        }
    }

    // 2d) Import downloads aria2 has but the task list does not (e.g. session restored without
    //     tasks.json, or downloads added through another RPC client).
    for (si, st) in all.iter().enumerate() {
        if used[si] || !eligible(st) {
            continue;
        }
        // Skip metadata containers and files belonging to a known task.
        if tasks.iter().any(|t| {
            t.gid == st.gid
                || t.meta_gid.as_deref() == Some(st.gid.as_str())
                || st.following.as_deref().map_or(false, |f| {
                    t.gid == f || t.meta_gid.as_deref() == Some(f)
                })
                || st.belongs_to.as_deref().map_or(false, |b| {
                    t.gid == b || t.meta_gid.as_deref() == Some(b)
                })
        }) {
            continue;
        }
        let mut urls: Vec<String> = Vec::new();
        for f in &st.files {
            for u in &f.uris {
                if !u.uri.is_empty() && !urls.contains(&u.uri) {
                    urls.push(u.uri.clone());
                }
            }
        }
        let is_magnet = urls.first().map_or(false, |u| u.starts_with("magnet:"));
        let kind = if is_magnet {
            SourceKind::Magnet
        } else if st.bittorrent.is_some() || st.info_hash.as_deref().map_or(false, |h| !h.is_empty()) {
            SourceKind::Torrent
        } else {
            SourceKind::Uri
        };
        let name = {
            let bt = st.bt_name();
            if !bt.is_empty() {
                bt
            } else {
                let file = st.primary_file().map(|f| file_name_of(&f.path)).unwrap_or_default();
                if !is_metadata_placeholder(&file) && !file.is_empty() {
                    file
                } else {
                    urls.first().map(|u| initial_name(u)).unwrap_or_else(|| t("未知檔案").to_string())
                }
            }
        };
        let id = *next_id;
        *next_id += 1;
        let mut task = Task::new(
            id,
            kind,
            urls,
            st.dir.clone().unwrap_or_default(),
            String::new(),
            name,
            None,
            TaskOptions::default(),
        );
        task.apply_status(st);
        task.gid = st.gid.clone();
        tasks.push(task);
        report.created.push(id);
        report.changed = true;
    }

    report
}

/// URLs that differ only by a trailing `#fragment` or by magnet `dn=` naming still match.
fn urls_same_kind(a: &str, b: &str) -> bool {
    let strip = |s: &str| s.split('#').next().unwrap_or(s).to_string();
    if a.starts_with("magnet:") && b.starts_with("magnet:") {
        let xt = |s: &str| {
            s.split('&')
                .find(|p| p.starts_with("xt="))
                .map(|p| p.to_ascii_lowercase())
        };
        return xt(a).is_some() && xt(a) == xt(b);
    }
    strip(a) == strip(b)
}

// ---------------------------------------------------------------------------
// Filters, sorting and counts
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    Active,
    Complete,
    Paused,
    Error,
    Category(Category),
}

impl Filter {
    pub fn matches(&self, task: &Task) -> bool {
        match self {
            Filter::All => task.status != TaskStatus::Removed,
            Filter::Active => matches!(task.status, TaskStatus::Active | TaskStatus::Waiting),
            Filter::Complete => task.status == TaskStatus::Complete,
            Filter::Paused => task.status == TaskStatus::Paused,
            Filter::Error => task.status == TaskStatus::Error,
            Filter::Category(c) => task.status != TaskStatus::Removed && task.category() == *c,
        }
    }
}

pub fn count_filter(tasks: &[Task], filter: Filter) -> usize {
    tasks.iter().filter(|t| filter.matches(t)).count()
}

/// List-view columns, in display order.
pub const COLUMN_COUNT: usize = 12;

/// Compare two tasks for sorting by column index. Returns `Ordering`.
pub fn compare_tasks(a: &Task, b: &Task, col: usize, asc: bool) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let ord = match col {
        0 => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        1 => a.total_length.cmp(&b.total_length),
        2 => a.completed_length.cmp(&b.completed_length),
        3 => a.progress().partial_cmp(&b.progress()).unwrap_or(Ordering::Equal),
        4 => a.speed.cmp(&b.speed),
        5 => a.eta().unwrap_or(u64::MAX).cmp(&b.eta().unwrap_or(u64::MAX)),
        6 => (a.status as u8).cmp(&(b.status as u8)),
        7 => a.connections.cmp(&b.connections),
        8 => a.category().code().cmp(&b.category().code()),
        9 => a.path.to_lowercase().cmp(&b.path.to_lowercase()),
        10 => a.urls.first().cloned().unwrap_or_default().cmp(&b.urls.first().cloned().unwrap_or_default()),
        11 => a.completed_at.cmp(&b.completed_at),
        _ => a.id.cmp(&b.id),
    };
    let ord = if asc { ord } else { ord.reverse() };
    if ord == Ordering::Equal {
        a.id.cmp(&b.id)
    } else {
        ord
    }
}

// ---------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TaskStore {
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub next_id: u64,
}

/// `%LOCALAPPDATA%\DL8`
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir());
    let dir = base.join("DL8");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn tasks_file() -> PathBuf {
    data_dir().join("tasks.json")
}

pub fn session_file() -> PathBuf {
    data_dir().join("session.aria2")
}

pub fn log_file() -> PathBuf {
    data_dir().join("aria2.log")
}

impl TaskStore {
    pub fn load() -> TaskStore {
        let path = tasks_file();
        let Ok(text) = std::fs::read_to_string(&path) else {
            return TaskStore {
                tasks: Vec::new(),
                next_id: 1,
            };
        };
        let mut store: TaskStore = serde_json::from_str(&text).unwrap_or_default();
        let max_id = store.tasks.iter().map(|t| t.id).max().unwrap_or(0);
        store.next_id = store.next_id.max(max_id + 1).max(1);
        // Tasks that were active when the app died are considered waiting until aria2 reports.
        for t in store.tasks.iter_mut() {
            if t.status == TaskStatus::Active {
                t.status = TaskStatus::Waiting;
            }
            t.speed = 0;
            t.connections = 0;
            t.synced = false;
        }
        store
    }

    pub fn save(&self) -> bool {
        let path = tasks_file();
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return false;
        };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, json.as_bytes()).is_err() {
            return false;
        }
        std::fs::rename(&tmp, &path).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aria2::GlobalStat;

    #[test]
    fn size_formatting_uses_binary_units() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(10 * 1024 * 1024), "10.0 MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.00 GB");
        assert_eq!(format_size_known(0), "—");
        assert_eq!(format_size_known(2048), "2.0 KB");
    }

    #[test]
    fn speed_and_eta_formatting() {
        assert_eq!(format_speed(0), "0 B/s");
        assert_eq!(format_speed(512), "512 B/s");
        assert_eq!(format_speed(1536), "1.5 KB/s");
        assert_eq!(format_speed(2 * 1024 * 1024), "2.0 MB/s");
        assert_eq!(format_eta(None), "—");
        assert_eq!(format_eta(Some(0)), "0:00:00");
        assert_eq!(format_eta(Some(59)), "0:00:59");
        assert_eq!(format_eta(Some(3661)), "1:01:01");
        assert_eq!(format_eta(Some(25 * 3600 + 5)), "25:00:05");
        assert_eq!(eta_seconds(1000, 0), None);
        assert_eq!(eta_seconds(1000, 100), Some(10));
        assert_eq!(eta_seconds(1001, 100), Some(11));
        assert_eq!(format_limit_kb(0), t("不限"));
        assert_eq!(format_limit_kb(512 * 1024), "512 KB/s");
        assert_eq!(format_limit_kb(1024 * 1024), "1.00 MB/s");
        assert_eq!(format_unix_time(0), "");
    }

    #[test]
    fn classification_covers_all_categories_and_cases() {
        let cases: &[(&str, Category)] = &[
            ("movie.MP4", Category::Video),
            ("clip.mkv", Category::Video),
            ("a.ts", Category::Video),
            ("song.flac", Category::Music),
            ("a.opus", Category::Music),
            ("pic.JPEG", Category::Image),
            ("icon.webp", Category::Image),
            ("doc.pdf", Category::Document),
            ("sheet.xlsx", Category::Document),
            ("book.epub", Category::Document),
            ("notes.md", Category::Document),
            ("pack.zip", Category::Archive),
            ("disk.iso", Category::Archive),
            ("linux.tar.gz", Category::Archive),
            ("app.exe", Category::Software),
            ("pkg.msix", Category::Software),
            ("game.apk", Category::Software),
            ("weird.xyz", Category::Other),
            ("noext", Category::Other),
            (".bashrc", Category::Other),
            ("[METADATA]abcdef", Category::Other),
        ];
        for (name, want) in cases {
            assert_eq!(classify_name(name), *want, "name={name}");
        }
        // Every category is reachable.
        for c in ALL_CATEGORIES {
            assert!(!c.key().is_empty());
            assert_eq!(Category::from_code(c.code()), c);
        }
        assert_eq!(effective_category(Some(Category::Music), "movie.mp4"), Category::Music);
        assert_eq!(effective_category(None, "movie.mp4"), Category::Video);
    }

    #[test]
    fn source_validation_accepts_supported_inputs() {
        assert_eq!(parse_source("http://example.com/a.zip").unwrap().kind, SourceKind::Uri);
        assert_eq!(parse_source("  https://example.com/a ").unwrap().kind, SourceKind::Uri);
        assert_eq!(parse_source("ftp://ftp.example.com/a.iso").unwrap().kind, SourceKind::Uri);
        assert_eq!(
            parse_source("magnet:?xt=urn:btih:0123456789abcdef&dn=x").unwrap().kind,
            SourceKind::Magnet
        );
        assert!(parse_source("").is_err());
        assert!(parse_source("   ").is_err());
        assert!(parse_source("http://").is_err());
        assert!(parse_source("not a url").is_err());
        assert!(parse_source("file:///C:/x").is_err());
        assert!(parse_source("magnet:?dn=noxt").is_err());
        // Missing .torrent file is rejected with a localised error.
        let e = parse_source(r"C:\definitely\missing\file.torrent").unwrap_err();
        assert!(e.contains("file.torrent"));
        // Multiline: comments and blank lines ignored.
        let list = parse_source_lines("# comment\n\nhttp://a/1\nmagnet:?xt=urn:btih:abc\n").unwrap();
        assert_eq!(list.len(), 2);
        assert!(parse_source_lines("  \n# only comments\n").is_err());
        let bad = parse_source_lines("http://ok/1\nnonsense").unwrap_err();
        assert!(bad.contains("nonsense"));
    }

    #[test]
    fn range_and_checksum_validation() {
        assert!(validate_range("8", 1, 16, "split").is_ok());
        assert!(validate_range("0", 1, 16, "split").is_err());
        assert!(validate_range("17", 1, 16, "split").is_err());
        assert!(validate_range("abc", 1, 16, "split").is_err());
        assert!(validate_range("0", 0, 1_000_000, "limit").is_ok());
        let hex64 = "a".repeat(64);
        assert_eq!(build_checksum("sha-256", &hex64).unwrap(), format!("sha-256={hex64}"));
        assert_eq!(build_checksum("none", "").unwrap(), "");
        assert!(build_checksum("sha-256", "abc").is_err());
        assert!(build_checksum("sha-256", &"z".repeat(64)).is_err());
        assert!(build_checksum("sha-1", &"a".repeat(40)).is_ok());
        assert!(build_checksum("md5", &"A".repeat(32)).is_ok());
        assert!(build_checksum("crc32", "abcd").is_err());
    }

    fn sample_status(gid: &str, status: &str) -> Aria2Status {
        Aria2Status {
            gid: gid.to_string(),
            status: status.to_string(),
            total_length: "1000".into(),
            completed_length: "500".into(),
            download_speed: "100".into(),
            connections: "4".into(),
            ..Default::default()
        }
    }

    #[test]
    fn apply_status_updates_fields_and_name() {
        let mut t = Task::new(
            1,
            SourceKind::Magnet,
            vec!["magnet:?xt=urn:btih:abc".into()],
            r"C:\dl".into(),
            String::new(),
            "Magnet 中繼資料".into(),
            None,
            TaskOptions::default(),
        );
        let mut st = sample_status("g1", "active");
        st.dir = Some(r"C:\dl".into());
        st.files = vec![crate::aria2::FileEntry {
            index: "1".into(),
            path: "[METADATA]abc".into(),
            length: "1000".into(),
            completed_length: "500".into(),
            selected: "true".into(),
            uris: vec![],
        }];
        t.apply_status(&st);
        assert_eq!(t.status, TaskStatus::Active);
        assert_eq!(t.total_length, 1000);
        assert_eq!(t.speed, 100);
        assert_eq!(t.connections, 4);
        // Metadata placeholder must not replace the display name.
        assert_eq!(t.name, "Magnet 中繼資料");

        let mut real = sample_status("g2", "active");
        real.dir = Some(r"C:\dl".into());
        real.bittorrent = Some(crate::aria2::BtInfo {
            name: "Ubuntu.iso".into(),
            ..Default::default()
        });
        real.files = vec![crate::aria2::FileEntry {
            index: "1".into(),
            path: r"C:\dl\Ubuntu.iso".into(),
            length: "1000".into(),
            completed_length: "500".into(),
            selected: "true".into(),
            uris: vec![],
        }];
        t.apply_status(&real);
        assert_eq!(t.name, "Ubuntu.iso");
        assert_eq!(t.path, r"C:\dl\Ubuntu.iso");
        t.apply_status(&sample_status("g2", "complete"));
        assert_eq!(t.status, TaskStatus::Complete);
        assert!(t.completed_at > 0);
        assert_eq!(t.speed, 0);
        assert_eq!(t.progress(), 0.5);
    }

    #[test]
    fn snapshot_follows_metadata_gid_and_reports_completion() {
        let mut tasks = vec![Task::new(
            1,
            SourceKind::Magnet,
            vec!["magnet:?xt=urn:btih:abc".into()],
            r"C:\dl".into(),
            String::new(),
            "Magnet 中繼資料".into(),
            None,
            TaskOptions::default(),
        )];
        tasks[0].gid = "meta".into();
        tasks[0].status = TaskStatus::Active;
        let mut next_id = 2u64;

        // Snapshot 1: metadata container complete with followedBy -> real gid.
        let mut snap = Snapshot::default();
        let mut meta = sample_status("meta", "complete");
        meta.followed_by = vec!["real".into()];
        let mut real = sample_status("real", "active");
        real.connections = "6".into();
        real.download_speed = "500".into();
        snap.active.push(real);
        snap.stopped.push(meta);
        let r = apply_snapshot(&mut tasks, &snap, &mut next_id);
        assert_eq!(tasks.len(), 1, "metadata container must not create a second task");
        assert_eq!(tasks[0].gid, "real");
        assert_eq!(tasks[0].meta_gid.as_deref(), Some("meta"));
        assert_eq!(tasks[0].status, TaskStatus::Active);
        assert_eq!(tasks[0].connections, 6);
        assert!(r.completed.is_empty());

        // Snapshot 2: the real download completes.
        let mut snap2 = Snapshot::default();
        let mut done = sample_status("real", "complete");
        done.completed_length = "1000".into();
        snap2.stopped.push(done);
        let r2 = apply_snapshot(&mut tasks, &snap2, &mut next_id);
        assert_eq!(tasks[0].status, TaskStatus::Complete);
        assert_eq!(r2.completed, vec![1]);
        assert!(r2.missing.is_empty());

        // Completed tasks never regress and are not reported missing.
        let snap3 = Snapshot::default();
        let r3 = apply_snapshot(&mut tasks, &snap3, &mut next_id);
        assert_eq!(tasks[0].status, TaskStatus::Complete);
        assert!(r3.missing.is_empty());
    }

    #[test]
    fn snapshot_matches_by_url_imports_unknown_and_flags_missing() {
        let mut tasks = vec![
            Task::new(
                1,
                SourceKind::Uri,
                vec!["http://host/file.bin".into()],
                r"C:\dl".into(),
                String::new(),
                "file.bin".into(),
                None,
                TaskOptions::default(),
            ),
            Task::new(
                2,
                SourceKind::Uri,
                vec!["http://host/gone.bin".into()],
                r"C:\dl".into(),
                String::new(),
                "gone.bin".into(),
                None,
                TaskOptions::default(),
            ),
        ];
        tasks[0].status = TaskStatus::Paused;
        tasks[1].status = TaskStatus::Paused;
        let mut next_id = 3u64;

        let mut snap = Snapshot::default();
        let mut st = sample_status("fresh-gid", "paused");
        st.files = vec![crate::aria2::FileEntry {
            index: "1".into(),
            path: r"C:\dl\file.bin".into(),
            length: "1000".into(),
            completed_length: "500".into(),
            selected: "true".into(),
            uris: vec![crate::aria2::UriEntry {
                uri: "http://host/file.bin".into(),
                status: "used".into(),
            }],
        }];
        snap.waiting.push(st);
        // Unknown download added outside our task list.
        let mut unknown = sample_status("other", "active");
        unknown.files = vec![crate::aria2::FileEntry {
            index: "1".into(),
            path: r"C:\dl\mystery.mp4".into(),
            length: "1000".into(),
            completed_length: "10".into(),
            selected: "true".into(),
            uris: vec![crate::aria2::UriEntry {
                uri: "http://host/mystery.mp4".into(),
                status: "used".into(),
            }],
        }];
        snap.active.push(unknown);
        snap.stat = GlobalStat::default();

        let r = apply_snapshot(&mut tasks, &snap, &mut next_id);
        assert_eq!(tasks[0].gid, "fresh-gid");
        assert_eq!(tasks[0].total_length, 1000);
        assert!(tasks[0].synced);
        assert_eq!(r.missing, vec![2]);
        assert_eq!(r.created.len(), 1);
        assert_eq!(tasks.len(), 3);
        let imported = &tasks[2];
        assert_eq!(imported.id, 3);
        assert_eq!(imported.name, "mystery.mp4");
        assert_eq!(imported.category(), Category::Video);
        assert_eq!(imported.status, TaskStatus::Active);
    }

    #[test]
    fn filters_counts_and_sorting() {
        let mut a = Task::new(1, SourceKind::Uri, vec!["http://x/a.mp4".into()], "".into(), "".into(), "a.mp4".into(), None, TaskOptions::default());
        let mut b = Task::new(2, SourceKind::Uri, vec!["http://x/b.zip".into()], "".into(), "".into(), "b.zip".into(), None, TaskOptions::default());
        let c = Task::new(3, SourceKind::Uri, vec!["http://x/c.pdf".into()], "".into(), "".into(), "c.pdf".into(), None, TaskOptions::default());
        a.status = TaskStatus::Active;
        a.total_length = 100;
        a.completed_length = 50;
        a.speed = 10;
        b.status = TaskStatus::Complete;
        b.total_length = 500;
        // c stays waiting
        let tasks = vec![a, b, c];
        assert_eq!(count_filter(&tasks, Filter::All), 3);
        assert_eq!(count_filter(&tasks, Filter::Active), 2);
        assert_eq!(count_filter(&tasks, Filter::Complete), 1);
        assert_eq!(count_filter(&tasks, Filter::Paused), 0);
        assert_eq!(count_filter(&tasks, Filter::Error), 0);
        assert_eq!(count_filter(&tasks, Filter::Category(Category::Video)), 1);
        assert_eq!(count_filter(&tasks, Filter::Category(Category::Archive)), 1);
        assert_eq!(count_filter(&tasks, Filter::Category(Category::Music)), 0);

        let mut order: Vec<&Task> = tasks.iter().collect();
        order.sort_by(|x, y| compare_tasks(x, y, 1, true));
        // Sizes: c = 0, a = 100, b = 500.
        assert_eq!(order.iter().map(|t| t.id).collect::<Vec<_>>(), vec![3, 1, 2]);
        order.sort_by(|x, y| compare_tasks(x, y, 1, false));
        assert_eq!(order.iter().map(|t| t.id).collect::<Vec<_>>(), vec![2, 1, 3]);
        order.sort_by(|x, y| compare_tasks(x, y, 2, true));
        // Completed bytes: b = 0 (id 2), c = 0 (id 3), a = 50 (id 1); ties broken by id.
        assert_eq!(order.iter().map(|t| t.id).collect::<Vec<_>>(), vec![2, 3, 1]);
        order.sort_by(|x, y| compare_tasks(x, y, 0, true));
        assert_eq!(order.iter().map(|t| t.id).collect::<Vec<_>>(), vec![1, 2, 3]);
        order.sort_by(|x, y| compare_tasks(x, y, 6, true));
        // Status order: Active(1) < Complete(4) < Waiting(2)? enum order is Active, Waiting, Paused, Error, Complete, Removed.
        let ids: Vec<u64> = order.iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![1, 3, 2]);
    }

    #[test]
    fn seeding_torrent_counts_as_complete() {
        let mut t = Task::new(
            1,
            SourceKind::Torrent,
            vec![],
            r"C:\dl".into(),
            String::new(),
            "bt.bin".into(),
            None,
            TaskOptions::default(),
        );
        let mut st = sample_status("g", "active");
        st.completed_length = "1000".into();
        st.total_length = "1000".into();
        st.seeder = Some("true".into());
        t.apply_status(&st);
        assert_eq!(t.status, TaskStatus::Complete);
        assert!(t.completed_at > 0);
        // still seeding on the next poll: stays Complete
        t.apply_status(&st);
        assert_eq!(t.status, TaskStatus::Complete);
        // a downloading peer (not seeder) stays Active
        let mut leech = sample_status("g2", "active");
        leech.completed_length = "1000".into();
        leech.total_length = "1000".into();
        leech.seeder = Some("false".into());
        t.reset_for_retry();
        t.apply_status(&leech);
        assert_eq!(t.status, TaskStatus::Active);
    }

    #[test]
    fn task_store_roundtrip_in_temp_location() {
        // Persist and reload through serde only (does not touch the user's real data folder).
        let mut store = TaskStore {
            tasks: vec![Task::new(
                5,
                SourceKind::Torrent,
                vec!["http://x/t.torrent".into()],
                r"C:\dl".into(),
                "out.bin".into(),
                "out.bin".into(),
                Some(Category::Software),
                TaskOptions {
                    split: Some(8),
                    ..Default::default()
                },
            )],
            next_id: 6,
        };
        store.tasks[0].status = TaskStatus::Complete;
        store.tasks[0].completed_at = 1700000000;
        store.tasks[0].source_b64 = "AAAA".into();
        let json = serde_json::to_string(&store).unwrap();
        let back: TaskStore = serde_json::from_str(&json).unwrap();
        assert_eq!(back.next_id, 6);
        assert_eq!(back.tasks.len(), 1);
        let t = &back.tasks[0];
        assert_eq!(t.id, 5);
        assert_eq!(t.source, SourceKind::Torrent);
        assert_eq!(t.category, Some(Category::Software));
        assert_eq!(t.category(), Category::Software);
        assert_eq!(t.options.split, Some(8));
        assert_eq!(t.status, TaskStatus::Complete);
        assert_eq!(t.source_b64, "AAAA");
        // Old/partial JSON must still parse thanks to serde defaults.
        let minimal: Task = serde_json::from_str(r#"{"id":1,"name":"x.mp4","gid":"g"}"#).unwrap();
        assert_eq!(minimal.status, TaskStatus::Waiting);
        assert_eq!(minimal.urls.len(), 0);
    }
}
