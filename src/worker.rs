//! Background aria2 worker: owns the `aria2c.exe` child process, talks JSON-RPC over localhost,
//! polls download state and reports everything to the UI thread through a posted window message.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command as ProcCommand, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::aria2::{Aria2Status, GlobalStat, RpcClient, RpcError, TaskOptions, VersionInfo};
use crate::i18n::{t, tf};
use crate::settings::{Settings, FILE_ALLOCATION_OPTIONS};
use crate::task::{session_file, Snapshot, SourceKind};

pub const POLL_INTERVAL_MS: u64 = 750;
const RESTART_STABLE_SECS: u64 = 30;

/// Settings snapshot the worker needs to launch/configure aria2.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkerSettings {
    pub aria2_exe: String,
    /// 0 = automatically pick a free port.
    pub rpc_port: u16,
    pub default_dir: String,
    pub session_restore: bool,
    pub extra_args: String,
    pub max_concurrent: u32,
    pub max_conn_per_server: u32,
    pub default_split: u32,
    pub min_split_size_mb: u32,
    pub max_overall_limit_kb: u32,
    pub max_retries: u32,
    pub timeout_secs: u32,
    pub resume: bool,
    pub file_allocation: u8,
    pub proxy_url: String,
    pub proxy_user: String,
    pub proxy_pass: String,
    pub bt_listen_port: u16,
    pub bt_dht: bool,
    pub bt_lpd: bool,
    pub bt_pex: bool,
    pub bt_max_peers: u32,
    pub seed_ratio: f64,
    pub seed_time_min: u32,
    pub seed_after_complete: bool,
}

impl WorkerSettings {
    pub fn from_settings(s: &Settings, aria2_exe: &Path) -> WorkerSettings {
        WorkerSettings {
            aria2_exe: aria2_exe.to_string_lossy().into_owned(),
            rpc_port: s.rpc_port,
            default_dir: s.default_dir.clone(),
            session_restore: s.session_restore,
            extra_args: s.extra_args.clone(),
            max_concurrent: s.max_concurrent,
            max_conn_per_server: s.max_conn_per_server,
            default_split: s.default_split,
            min_split_size_mb: s.min_split_size_mb,
            max_overall_limit_kb: s.max_overall_limit_kb,
            max_retries: s.max_retries,
            timeout_secs: s.timeout_secs,
            resume: s.resume,
            file_allocation: s.file_allocation,
            proxy_url: s.proxy_url().unwrap_or_default(),
            proxy_user: s.proxy_user.clone(),
            proxy_pass: s.proxy_pass.clone(),
            bt_listen_port: s.bt_listen_port,
            bt_dht: s.bt_dht,
            bt_lpd: s.bt_lpd,
            bt_pex: s.bt_pex,
            bt_max_peers: s.bt_max_peers,
            seed_ratio: s.seed_ratio,
            seed_time_min: s.seed_time_min,
            seed_after_complete: s.seed_after_complete,
        }
    }

    /// Changing any of these requires relaunching aria2c (CLI-only options).
    pub fn launch_key(&self) -> String {
        format!(
            "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
            self.aria2_exe,
            self.rpc_port,
            self.default_dir,
            self.session_restore,
            self.extra_args,
            self.max_concurrent,
            self.max_conn_per_server,
            self.default_split,
            self.min_split_size_mb,
            self.max_retries,
            self.timeout_secs,
            self.resume,
            self.file_allocation,
            self.proxy_url,
            self.proxy_user,
            self.proxy_pass,
            self.bt_listen_port,
            self.bt_dht,
            self.bt_lpd,
            self.bt_pex,
            self.bt_max_peers,
            self.seed_ratio,
            self.seed_time_min,
        ) + &format!("|{}", self.seed_after_complete)
    }
}

#[derive(Clone, Debug)]
pub struct AddRequest {
    pub id: u64,
    pub kind: SourceKind,
    pub urls: Vec<String>,
    pub dir: String,
    pub out: String,
    pub options: TaskOptions,
    /// Base64 contents of `.torrent` / `.metalink` sources.
    pub source_b64: String,
    /// Start immediately (false = add paused).
    pub auto_start: bool,
}

#[derive(Debug)]
pub enum Command {
    Add(AddRequest),
    Pause(String),
    Resume(String),
    PauseAll,
    ResumeAll,
    Remove { gid: String, purge: bool },
    Purge,
    ChangeOption { gid: String, key: String, value: String },
    ChangeGlobal { key: String, value: String },
    Settings(Box<WorkerSettings>),
    SaveSession,
    Shutdown,
}

#[derive(Debug)]
pub enum WorkerEvent {
    /// Periodic state snapshot (active + waiting + stopped + global stat).
    Snapshot(Box<Snapshot>),
    /// Connection/version state changed.
    ConnState { connected: bool, version: String, message: String },
    /// A queued download was accepted by aria2 and received this GID.
    Added { id: u64, gid: String },
    /// Adding failed (invalid torrent, RPC error, ...).
    AddFailed { id: u64, message: String },
    /// aria2 needs a restart / was restarted.
    Restarting(String),
    /// aria2 could not be started at all.
    Fatal(String),
    /// Log line for the aria2 log window.
    Log(String),
    /// Worker finished shutting down.
    Stopped,
}

/// Shared event queue that the worker fills and the UI thread drains on `WM_APP_WORKER`.
pub struct EventQueue {
    pub hwnd: isize,
    pub events: Mutex<VecDeque<WorkerEvent>>,
}

impl EventQueue {
    pub fn new(hwnd: isize) -> Arc<Self> {
        Arc::new(EventQueue {
            hwnd,
            events: Mutex::new(VecDeque::new()),
        })
    }
    pub fn push(&self, ev: WorkerEvent) {
        if let Ok(mut q) = self.events.lock() {
            // Cap the queue so a stuck UI cannot grow memory without bound.
            if q.len() < 4096 {
                q.push_back(ev);
            }
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                Some(windows::Win32::Foundation::HWND(self.hwnd as *mut std::ffi::c_void)),
                crate::commands::WM_APP_WORKER,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// aria2c.exe resolution
// ---------------------------------------------------------------------------

/// Find `aria2c.exe`: custom path -> next to the exe -> PATH. Returns a localised error otherwise.
pub fn resolve_aria2_exe(custom: &str) -> Result<PathBuf, String> {
    let custom = custom.trim();
    if !custom.is_empty() {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Ok(p);
        }
        return Err(tf("找不到自訂的 aria2c.exe：{}", &[custom]));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("aria2c.exe");
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let p = dir.join("aria2c.exe");
            if p.is_file() {
                return Ok(p);
            }
        }
    }
    Err(t(
        "找不到 aria2c.exe。請將 aria2c.exe 放在 dl8.exe 相同的資料夾，或在「選項 → 進階」指定路徑。",
    )
    .to_string())
}

/// Split the "extra aria2 arguments" string honouring double quotes.
pub fn split_extra_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in s.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Build the aria2c command line (without the program name).
pub fn build_args(
    s: &WorkerSettings,
    port: u16,
    token: &str,
    gui_pid: u32,
    session: &Path,
    include_session_input: bool,
) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    let mut push = |k: &str, v: &str| a.push(format!("--{k}={v}"));
    push("enable-rpc", "true");
    push("rpc-listen-all", "false");
    push("rpc-listen-port", &port.to_string());
    push("rpc-secret", token);
    push("stop-with-process", &gui_pid.to_string());
    push("continue", if s.resume { "true" } else { "false" });
    push("dir", &s.default_dir);
    push(
        "file-allocation",
        FILE_ALLOCATION_OPTIONS
            .get(s.file_allocation as usize)
            .copied()
            .unwrap_or("none"),
    );
    push("summary-interval", "0");
    push("quiet", "true");
    push("save-session", &session.to_string_lossy());
    push("save-session-interval", "30");
    if include_session_input {
        push("input-file", &session.to_string_lossy());
    }
    push("max-concurrent-downloads", &s.max_concurrent.to_string());
    push("max-connection-per-server", &s.max_conn_per_server.to_string());
    push("split", &s.default_split.to_string());
    push("min-split-size", &format!("{}M", s.min_split_size_mb));
    if s.max_overall_limit_kb > 0 {
        push(
            "max-overall-download-limit",
            &(s.max_overall_limit_kb as u64 * 1024).to_string(),
        );
    }
    push("max-tries", &s.max_retries.to_string());
    push("timeout", &s.timeout_secs.to_string());
    push("bt-save-metadata", "true");
    push("bt-load-saved-metadata", "true");
    push("follow-torrent", "true");
    push("enable-dht", if s.bt_dht { "true" } else { "false" });
    push("enable-dht6", if s.bt_dht { "true" } else { "false" });
    push("bt-enable-lpd", if s.bt_lpd { "true" } else { "false" });
    push("enable-peer-exchange", if s.bt_pex { "true" } else { "false" });
    push("bt-max-peers", &s.bt_max_peers.to_string());
    if s.bt_listen_port > 0 {
        push("listen-port", &s.bt_listen_port.to_string());
    }
    if s.seed_after_complete {
        push("seed-ratio", &format!("{:.2}", s.seed_ratio));
        if s.seed_time_min > 0 {
            push("seed-time", &s.seed_time_min.to_string());
        }
    } else {
        push("seed-ratio", "0.0");
        push("seed-time", "0");
    }
    if !s.proxy_url.is_empty() {
        push("all-proxy", &s.proxy_url);
        if !s.proxy_user.is_empty() {
            push("all-proxy-user", &s.proxy_user);
        }
        if !s.proxy_pass.is_empty() {
            push("all-proxy-passwd", &s.proxy_pass);
        }
    }
    for extra in split_extra_args(&s.extra_args) {
        a.push(extra);
    }
    a
}

fn find_free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .ok()
        .and_then(|l| l.local_addr().ok())
        .map(|a| a.port())
        .unwrap_or(6800)
}

fn random_token() -> String {
    use rand::distributions::Alphanumeric;
    use rand::Rng;
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(28)
        .map(char::from)
        .collect()
}

// ---------------------------------------------------------------------------
// Running instance
// ---------------------------------------------------------------------------

struct Running {
    child: Child,
    port: u16,
    rpc: RpcClient,
    version: String,
}

impl Running {
    fn pid(&self) -> u32 {
        self.child.id()
    }
    fn kill_and_wait(&mut self) {
        let _ = self.rpc.call_timeout("aria2.forceShutdown", json!([]), Some(500));
        for _ in 0..25 {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Worker {
    rx: Receiver<Command>,
    queue: Arc<EventQueue>,
    settings: WorkerSettings,
    session: PathBuf,
    log: PathBuf,
    running: Option<Running>,
    launch_key: String,
    connected: bool,
    version: String,
    last_conn_message: String,
    restart_count: u32,
    restart_at: Option<Instant>,
    consecutive_failures: u32,
    shutting_down: bool,
}

impl Worker {
    /// Spawn the worker thread. `hwnd` is the main window handle (kept as raw isize).
    pub fn spawn(
        hwnd: isize,
        initial: WorkerSettings,
    ) -> (Sender<Command>, Arc<EventQueue>, std::thread::JoinHandle<()>) {
        let (tx, rx) = std::sync::mpsc::channel::<Command>();
        let queue = EventQueue::new(hwnd);
        let q = queue.clone();
        let handle = std::thread::Builder::new()
            .name("aria2-worker".into())
            .spawn(move || {
                let mut w = Worker {
                    rx,
                    queue: q,
                    session: session_file(),
                    log: crate::task::log_file(),
                    launch_key: initial.launch_key(),
                    settings: initial,
                    running: None,
                    connected: false,
                    version: String::new(),
                    last_conn_message: String::new(),
                    restart_count: 0,
                    restart_at: None,
                    consecutive_failures: 0,
                    shutting_down: false,
                };
                w.run();
            })
            .expect("spawn worker thread");
        (tx, queue, handle)
    }

    fn log_line(&self, line: &str) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.log) {
            let ts = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let _ = writeln!(f, "[{ts}] {line}");
        }
    }

    fn emit_conn(&mut self, connected: bool, message: String) {
        if self.connected != connected || self.last_conn_message != message {
            self.connected = connected;
            self.last_conn_message = message.clone();
            self.queue.push(WorkerEvent::ConnState {
                connected,
                version: self.version.clone(),
                message,
            });
        }
    }

    fn launch(&mut self) -> Result<(), String> {
        let exe = PathBuf::from(&self.settings.aria2_exe);
        if !exe.is_file() {
            return Err(t("找不到 aria2c.exe。請將 aria2c.exe 放在 dl8.exe 相同的資料夾，或在「選項 → 進階」指定路徑。").to_string());
        }
        let def_dir = PathBuf::from(&self.settings.default_dir);
        let _ = std::fs::create_dir_all(&def_dir);
        let _ = std::fs::create_dir_all(self.session.parent().unwrap_or(Path::new(".")));

        // Session file: create when missing; truncate when session restore is disabled.
        let session_len = std::fs::metadata(&self.session).map(|m| m.len()).unwrap_or(0);
        let include_input = self.settings.session_restore && session_len > 0;
        if self.settings.session_restore {
            if session_len == 0 {
                let _ = std::fs::write(&self.session, b"");
            }
        } else {
            let _ = std::fs::write(&self.session, b"");
        }

        let port = if self.settings.rpc_port > 0 {
            self.settings.rpc_port
        } else {
            find_free_port()
        };
        let token = random_token();
        let gui_pid = std::process::id();
        let args = build_args(&self.settings, port, &token, gui_pid, &self.session, include_input);

        let logf = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .ok();
        let mut cmd = ProcCommand::new(&exe);
        cmd.args(&args)
            .stdin(Stdio::null())
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        match (&logf, &logf) {
            (Some(f1), Some(f2)) => {
                if let (Ok(a), Ok(b)) = (f1.try_clone(), f2.try_clone()) {
                    cmd.stdout(Stdio::from(a)).stderr(Stdio::from(b));
                } else {
                    cmd.stdout(Stdio::null()).stderr(Stdio::null());
                }
            }
            _ => {
                cmd.stdout(Stdio::null()).stderr(Stdio::null());
            }
        }
        self.log_line(&format!(
            "starting aria2c: {} {} (port {})",
            exe.display(),
            args.join(" "),
            port
        ));
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                return Err(tf("無法啟動 aria2c.exe：{}", &[&e.to_string()]));
            }
        };

        let rpc = RpcClient::new(port, &token);
        let mut version = String::new();
        let deadline = Instant::now() + Duration::from_secs(8);
        loop {
            if let Ok(Some(status)) = child.try_wait() {
                return Err(tf(
                    "aria2c.exe 啟動後立即結束（代碼 {}）。請檢查「工具 → aria2 日誌」。",
                    &[&status.code().unwrap_or(-1).to_string()],
                ));
            }
            match rpc.call_timeout("aria2.getVersion", json!([]), Some(400)) {
                Ok(v) => {
                    let info: VersionInfo = serde_json::from_value(v).unwrap_or_default();
                    version = info.version;
                    break;
                }
                Err(_) => {
                    if Instant::now() >= deadline {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(t("aria2c.exe 啟動逾時，無法連線到 RPC 連接埠。").to_string());
                    }
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }
        self.version = version.clone();
        self.connected = false;
        self.running = Some(Running {
            child,
            port,
            rpc,
            version,
        });
        Ok(())
    }

    fn start(&mut self) {
        match self.launch() {
            Ok(()) => {
                self.log_line("aria2 started");
                self.emit_conn(true, String::new());
            }
            Err(e) => {
                self.log_line(&format!("launch failed: {e}"));
                self.queue.push(WorkerEvent::Fatal(e));
            }
        }
    }

    fn stop_running(&mut self, graceful: bool) {
        if let Some(mut r) = self.running.take() {
            if graceful {
                let _ = r.rpc.call_timeout("aria2.saveSession", json!([]), Some(500));
                self.log_line("shutting down aria2");
                let _ = r.rpc.call_timeout("aria2.shutdown", json!([]), Some(700));
                // aria2 1.37 normally needs ~4 s to finish its graceful shutdown.
                for _ in 0..85 {
                    if let Ok(Some(_)) = r.child.try_wait() {
                        self.log_line("aria2 exited");
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
            r.kill_and_wait();
            self.log_line("aria2 killed");
        }
    }

    fn relaunch(&mut self) {
        self.stop_running(true);
        self.consecutive_failures = 0;
        self.connected = false;
        match self.launch() {
            Ok(()) => {
                self.emit_conn(true, String::new());
            }
            Err(e) => {
                self.emit_conn(false, e.clone());
                self.queue.push(WorkerEvent::Fatal(e));
            }
        }
    }

    fn run(&mut self) {
        self.start();
        if self.running.is_none() {
            // Fatal already emitted; keep pumping commands so Shutdown can finish cleanly.
            while let Ok(cmd) = self.rx.recv() {
                if matches!(cmd, Command::Shutdown) {
                    break;
                }
            }
            self.queue.push(WorkerEvent::Stopped);
            return;
        }
        let mut next_poll = Instant::now();
        loop {
            let wait = next_poll
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(80));
            match self.rx.recv_timeout(wait) {
                Ok(cmd) => {
                    let stop = self.handle(cmd);
                    if stop {
                        break;
                    }
                    // Drain any queued commands before polling again.
                    while let Ok(c2) = self.rx.try_recv() {
                        if self.handle(c2) {
                            self.shutting_down = true;
                            break;
                        }
                    }
                    if self.shutting_down {
                        break;
                    }
                    // Give aria2 a moment to apply changes, then poll soon.
                    next_poll = Instant::now() + Duration::from_millis(60);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.stop_running(true);
                    self.queue.push(WorkerEvent::Stopped);
                    return;
                }
            }
            if Instant::now() >= next_poll {
                self.poll();
                next_poll = Instant::now() + Duration::from_millis(POLL_INTERVAL_MS);
            }
        }
    }

    fn poll(&mut self) {
        let Some(run) = self.running.as_mut() else {
            return;
        };
        let result = (|| -> Result<Snapshot, RpcError> {
            let stat_v = run.rpc.call("aria2.getGlobalStat", json!([]))?;
            let stat: GlobalStat = serde_json::from_value(stat_v).unwrap_or_default();
            let active_v = run.rpc.call("aria2.tellActive", json!([]))?;
            let waiting_v = run.rpc.call("aria2.tellWaiting", json!([0, 1000]))?;
            let stopped_v = run.rpc.call("aria2.tellStopped", json!([0, 1000]))?;
            let parse = |v: Value| -> Vec<Aria2Status> { serde_json::from_value(v).unwrap_or_default() };
            Ok(Snapshot {
                active: parse(active_v),
                waiting: parse(waiting_v),
                stopped: parse(stopped_v),
                stat,
            })
        })();

        match result {
            Ok(snap) => {
                self.consecutive_failures = 0;
                // Reset the restart budget after a stable period.
                if let Some(at) = self.restart_at {
                    if at.elapsed().as_secs() >= RESTART_STABLE_SECS {
                        self.restart_count = 0;
                        self.restart_at = None;
                    }
                }
                self.emit_conn(true, String::new());
                self.queue.push(WorkerEvent::Snapshot(Box::new(snap)));
            }
            Err(e) => {
                if e.is_transport() {
                    self.consecutive_failures += 1;
                    let exited = self
                        .running
                        .as_mut()
                        .and_then(|r| r.child.try_wait().ok().flatten())
                        .is_some();
                    if exited || self.consecutive_failures >= 2 {
                        if self.restart_count < 1 {
                            self.restart_count += 1;
                            self.restart_at = Some(Instant::now());
                            let msg = t("aria2 已停止運作，正在自動重新啟動…").to_string();
                            self.log_line(&format!("aria2 unreachable ({e:?}); restarting"));
                            self.queue.push(WorkerEvent::Restarting(msg.clone()));
                            self.emit_conn(false, msg);
                            self.relaunch();
                        } else {
                            let msg = t("aria2 已停止運作且無法自動重新啟動，請檢查「工具 → aria2 日誌」。").to_string();
                            self.emit_conn(false, msg);
                        }
                    }
                } else {
                    self.log_line(&format!("rpc error: {}", e.message()));
                }
            }
        }
    }

    fn call(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let Some(run) = self.running.as_ref() else {
            return Err(RpcError::Transport(t("aria2 未連線").to_string()));
        };
        run.rpc.call(method, params)
    }

    fn save_session(&mut self) {
        if let Some(run) = self.running.as_ref() {
            let _ = run.rpc.call_timeout("aria2.saveSession", json!([]), Some(800));
        }
    }

    fn do_add(&mut self, req: &AddRequest) {
        let dir = if req.dir.trim().is_empty() {
            self.settings.default_dir.clone()
        } else {
            req.dir.clone()
        };
        let _ = std::fs::create_dir_all(&dir);
        let opts = req.options.to_aria2_map(&dir, &req.out, !req.auto_start);
        let result: Result<Value, RpcError> = match req.kind {
            SourceKind::Torrent => {
                self.call("aria2.addTorrent", json!([req.source_b64, [], opts]))
            }
            SourceKind::Metalink => self.call("aria2.addMetalink", json!([req.source_b64, opts])),
            SourceKind::Uri | SourceKind::Magnet => {
                let uris: Vec<Value> = req.urls.iter().cloned().map(Value::String).collect();
                self.call("aria2.addUri", json!([uris, opts]))
            }
        };
        match result {
            Ok(Value::String(gid)) => {
                self.log_line(&format!("added task {} -> gid {}", req.id, gid));
                self.queue.push(WorkerEvent::Added { id: req.id, gid });
                self.save_session();
            }
            Ok(other) => {
                self.queue.push(WorkerEvent::AddFailed {
                    id: req.id,
                    message: tf("aria2 回應格式錯誤：{}", &[&other.to_string()]),
                });
            }
            Err(e) => {
                self.queue.push(WorkerEvent::AddFailed {
                    id: req.id,
                    message: e.message(),
                });
            }
        }
    }

    /// Handle one command. Returns true when the worker should exit.
    fn handle(&mut self, cmd: Command) -> bool {
        match cmd {
            Command::Add(req) => {
                self.do_add(&req);
                false
            }
            Command::Pause(gid) => {
                if let Err(e) = self.call("aria2.pause", json!([gid])) {
                    if e.is_transport() {
                        return false;
                    }
                    let _ = self.call("aria2.forcePause", json!([gid]));
                }
                self.save_session();
                false
            }
            Command::Resume(gid) => {
                let _ = self.call("aria2.unpause", json!([gid]));
                self.save_session();
                false
            }
            Command::PauseAll => {
                let _ = self.call("aria2.pauseAll", json!([]));
                self.save_session();
                false
            }
            Command::ResumeAll => {
                let _ = self.call("aria2.unpauseAll", json!([]));
                self.save_session();
                false
            }
            Command::Remove { gid, purge } => {
                if !gid.is_empty() {
                    let _ = self.call("aria2.forceRemove", json!([gid]));
                }
                if purge {
                    let _ = self.call("aria2.purgeDownloadResult", json!([]));
                }
                self.save_session();
                false
            }
            Command::Purge => {
                let _ = self.call("aria2.purgeDownloadResult", json!([]));
                self.save_session();
                false
            }
            Command::ChangeOption { gid, key, value } => {
                let mut m = serde_json::Map::new();
                m.insert(key, Value::String(value));
                if let Err(e) = self.call("aria2.changeOption", json!([gid, Value::Object(m)])) {
                    self.log_line(&format!("changeOption failed: {}", e.message()));
                    self.queue.push(WorkerEvent::Log(format!(
                        "{}: {}",
                        t("無法套用任務選項"),
                        e.message()
                    )));
                }
                self.save_session();
                false
            }
            Command::ChangeGlobal { key, value } => {
                let mut m = serde_json::Map::new();
                m.insert(key, Value::String(value));
                if let Err(e) = self.call("aria2.changeGlobalOption", json!([Value::Object(m)])) {
                    self.log_line(&format!("changeGlobalOption failed: {}", e.message()));
                    self.queue.push(WorkerEvent::Log(format!(
                        "{}: {}",
                        t("無法套用全域選項"),
                        e.message()
                    )));
                }
                false
            }
            Command::Settings(new) => {
                let new = *new;
                let limit_changed = new.max_overall_limit_kb != self.settings.max_overall_limit_kb;
                if new.launch_key() != self.launch_key {
                    self.log_line("settings changed -> restarting aria2");
                    self.settings = new;
                    self.launch_key = self.settings.launch_key();
                    self.restart_count = 0;
                    self.restart_at = None;
                    self.relaunch();
                } else {
                    self.settings = new;
                    if limit_changed {
                        let bytes = self.settings.max_overall_limit_kb as u64 * 1024;
                        let _ = self.call(
                            "aria2.changeGlobalOption",
                            json!([{ "max-overall-download-limit": bytes.to_string() }]),
                        );
                    }
                }
                false
            }
            Command::SaveSession => {
                self.save_session();
                false
            }
            Command::Shutdown => {
                self.shutting_down = true;
                self.stop_running(true);
                self.queue.push(WorkerEvent::Stopped);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_settings() -> WorkerSettings {
        let s = Settings::default();
        WorkerSettings::from_settings(&s, Path::new(r"C:\app\aria2c.exe"))
    }

    #[test]
    fn extra_args_split_honours_quotes() {
        assert_eq!(
            split_extra_args("--all-proxy=http://a:1  --header \"Cookie: a=b\"  --x=1"),
            vec![
                "--all-proxy=http://a:1".to_string(),
                "--header".to_string(),
                "Cookie: a=b".to_string(),
                "--x=1".to_string()
            ]
        );
        assert!(split_extra_args("   ").is_empty());
        assert_eq!(split_extra_args("--user-agent=\"A B\""), vec!["--user-agent=A B".to_string()]);
    }

    #[test]
    fn build_args_contains_required_switches() {
        let mut s = sample_settings();
        s.max_overall_limit_kb = 512;
        s.rpc_port = 6800;
        let session = Path::new(r"C:\data\session.aria2");
        let args = build_args(&s, 6800, "secret-token", 4242, session, true);
        let joined = args.join("\n");
        for need in [
            "--enable-rpc=true",
            "--rpc-listen-all=false",
            "--rpc-listen-port=6800",
            "--rpc-secret=secret-token",
            "--stop-with-process=4242",
            "--continue=true",
            "--file-allocation=none",
            "--summary-interval=0",
            "--quiet=true",
            "--save-session=C:\\data\\session.aria2",
            "--save-session-interval=30",
            "--input-file=C:\\data\\session.aria2",
            "--max-concurrent-downloads=5",
            "--max-connection-per-server=4",
            "--split=4",
            "--min-split-size=1M",
            "--max-overall-download-limit=524288",
            "--max-tries=5",
            "--timeout=60",
            "--bt-max-peers=60",
            "--seed-ratio=1.00",
            "--enable-dht=true",
            "--bt-enable-lpd=true",
            "--enable-peer-exchange=true",
            "--bt-save-metadata=true",
            "--bt-load-saved-metadata=true",
            "--follow-torrent=true",
        ] {
            assert!(joined.contains(need), "missing {need} in:\n{joined}");
        }
        assert!(args.iter().any(|a| a.starts_with("--dir=")));
        // Without session input the flag disappears (session restore disabled).
        let args2 = build_args(&s, 7000, "t", 1, session, false);
        assert!(!args2.iter().any(|a| a.starts_with("--input-file=")));
        // Proxy + no seeding switches.
        s.proxy_url = "socks5://127.0.0.1:1080".into();
        s.proxy_user = "u".into();
        s.proxy_pass = "p".into();
        s.seed_after_complete = false;
        s.bt_listen_port = 6881;
        s.extra_args = "--x-test=1 --y=\"a b\"".into();
        let args3 = build_args(&s, 7000, "t", 1, session, false);
        let j3 = args3.join("\n");
        assert!(j3.contains("--all-proxy=socks5://127.0.0.1:1080"));
        assert!(j3.contains("--all-proxy-user=u"));
        assert!(j3.contains("--all-proxy-passwd=p"));
        assert!(j3.contains("--listen-port=6881"));
        assert!(j3.contains("--seed-ratio=0.0"));
        assert!(j3.contains("--seed-time=0"));
        assert!(args3.contains(&"--x-test=1".to_string()));
        assert!(args3.contains(&"--y=a b".to_string()));
    }

    #[test]
    fn launch_key_changes_with_every_cli_option() {
        let base = sample_settings();
        let mut other = base.clone();
        other.max_overall_limit_kb = 1024;
        // The global limit is applied live via changeGlobalOption, so it does not force a relaunch.
        assert_eq!(base.launch_key(), other.launch_key());
        let mut o2 = base.clone();
        o2.rpc_port = 6800;
        assert_ne!(base.launch_key(), o2.launch_key());
        let mut o3 = base.clone();
        o3.extra_args = "--x=1".into();
        assert_ne!(base.launch_key(), o3.launch_key());
        assert_eq!(base.launch_key(), base.clone().launch_key());
    }

    #[test]
    fn free_port_and_token_are_sane() {
        let p = find_free_port();
        assert!(p > 1024);
        let tok = random_token();
        assert_eq!(tok.len(), 28);
        assert_ne!(tok, random_token());
    }
}
