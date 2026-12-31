//! aria2 JSON-RPC protocol: data types, request/response helpers, error mapping, bitfield decoding
//! and option building. All networking lives in `worker.rs`; this module is pure and unit-tested.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::i18n::{t, tf};

pub const DEFAULT_RPC_PORT: u16 = 6800;

// ---------------------------------------------------------------------------
// Data model (serde mirrors of aria2's JSON)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UriEntry {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub status: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    #[serde(default)]
    pub index: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub length: String,
    #[serde(default)]
    pub completed_length: String,
    #[serde(default)]
    pub selected: String,
    #[serde(default)]
    pub uris: Vec<UriEntry>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BtInfo {
    #[serde(default)]
    pub announce_list: Vec<Vec<String>>,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub creation_date: Option<Value>,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Aria2Status {
    #[serde(default)]
    pub gid: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub total_length: String,
    #[serde(default)]
    pub completed_length: String,
    #[serde(default)]
    pub download_speed: String,
    #[serde(default)]
    pub upload_speed: String,
    #[serde(default)]
    pub connections: String,
    #[serde(default)]
    pub num_pieces: String,
    #[serde(default)]
    pub piece_length: String,
    #[serde(default)]
    pub bitfield: Option<String>,
    #[serde(default)]
    pub dir: Option<String>,
    #[serde(default)]
    pub files: Vec<FileEntry>,
    #[serde(default)]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    #[serde(default)]
    pub followed_by: Vec<String>,
    #[serde(default)]
    pub following: Option<String>,
    #[serde(default)]
    pub belongs_to: Option<String>,
    #[serde(default)]
    pub info_hash: Option<String>,
    #[serde(default)]
    pub bittorrent: Option<BtInfo>,
    #[serde(default)]
    pub verified_length: Option<String>,
    #[serde(default)]
    pub seeder: Option<String>,
}

impl Aria2Status {
    pub fn total(&self) -> u64 {
        num(&self.total_length)
    }
    pub fn completed(&self) -> u64 {
        num(&self.completed_length)
    }
    pub fn speed(&self) -> u64 {
        num(&self.download_speed)
    }
    pub fn connections(&self) -> u32 {
        num(&self.connections) as u32
    }
    pub fn pieces(&self) -> u32 {
        num(&self.num_pieces) as u32
    }
    pub fn piece_len(&self) -> u64 {
        num(&self.piece_length)
    }
    pub fn error_code(&self) -> u32 {
        self.error_code.as_deref().and_then(|s| s.parse().ok()).unwrap_or(0)
    }
    pub fn bt_name(&self) -> String {
        self.bittorrent.as_ref().map(|b| b.name.clone()).unwrap_or_default()
    }
    /// First file selected (or the first file) gives the primary save path.
    pub fn primary_file(&self) -> Option<&FileEntry> {
        self.files
            .iter()
            .find(|f| f.selected == "true")
            .or_else(|| self.files.first())
    }
    pub fn first_uri(&self) -> Option<String> {
        self.files
            .iter()
            .flat_map(|f| f.uris.iter())
            .map(|u| u.uri.clone())
            .find(|u| !u.is_empty())
    }
    /// For multi-file torrents aria2 lists the torrent root folder first; prefer the single
    /// file entry when there is exactly one, otherwise the torrent name.
    pub fn display_path(&self) -> String {
        self.primary_file().map(|f| f.path.clone()).unwrap_or_default()
    }
}

fn num(s: &str) -> u64 {
    s.trim().parse::<u64>().unwrap_or(0)
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalStat {
    #[serde(default)]
    pub download_speed: String,
    #[serde(default)]
    pub upload_speed: String,
    #[serde(default)]
    pub num_active: String,
    #[serde(default)]
    pub num_waiting: String,
    #[serde(default)]
    pub num_stopped: String,
    #[serde(default)]
    pub num_stopped_total: String,
}

impl GlobalStat {
    pub fn speed(&self) -> u64 {
        num(&self.download_speed)
    }
    pub fn active(&self) -> u32 {
        num(&self.num_active) as u32
    }
    pub fn waiting(&self) -> u32 {
        num(&self.num_waiting) as u32
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionInfo {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub enabled_features: Vec<String>,
}

// ---------------------------------------------------------------------------
// Bitfield decoding
// ---------------------------------------------------------------------------

/// Decode aria2's hex bitfield into one boolean per piece (MSB of the first byte = piece 0).
/// Bits beyond `num_pieces` are dropped; a short bitfield is padded with `false`.
pub fn bitfield_bits(hex: &str, num_pieces: usize) -> Vec<bool> {
    let trimmed = hex.trim().trim_start_matches("0x").trim_start_matches("0X");
    let bytes: Vec<u8> = trimmed
        .as_bytes()
        .chunks(2)
        .filter_map(|c| {
            if c.len() == 2 {
                let hi = (c[0] as char).to_digit(16)?;
                let lo = (c[1] as char).to_digit(16)?;
                Some(((hi << 4) | lo) as u8)
            } else {
                None
            }
        })
        .collect();
    let mut out = Vec::with_capacity(num_pieces);
    for i in 0..num_pieces {
        let byte = bytes.get(i / 8).copied().unwrap_or(0);
        out.push((byte >> (7 - (i % 8))) & 1 == 1);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceState {
    Pending,
    Downloading,
    Done,
}

/// Map aria2's completed-piece bitfield to the three-state piece grid. aria2 only marks
/// finished pieces in `bitfield`, so while a download is active the next `connections` pending
/// pieces after the contiguous completed prefix are shown as "downloading".
pub fn piece_states(
    bitfield: &str,
    num_pieces: u32,
    active: bool,
    connections: u32,
    completed_length: u64,
    total_length: u64,
) -> Vec<PieceState> {
    let n = num_pieces as usize;
    let mut bits = bitfield_bits(bitfield, n);
    // When piece counts are unavailable (e.g. HTTP servers without pieces), approximate with a
    // percentage-based bar so the grid still reflects progress.
    if n == 0 {
        return Vec::new();
    }
    if active && bits.iter().all(|b| !*b) && completed_length > 0 && completed_length < total_length {
        let done_pieces = ((completed_length as f64 / total_length.max(1) as f64) * n as f64) as usize;
        for b in bits.iter_mut().take(done_pieces.min(n)) {
            *b = true;
        }
    }
    let mut states: Vec<PieceState> = bits
        .iter()
        .map(|b| if *b { PieceState::Done } else { PieceState::Pending })
        .collect();
    if active {
        // Contiguous completed prefix: pieces right after it are the ones being fetched.
        let prefix = bits.iter().take_while(|b| **b).count();
        let conns = connections.clamp(1, 16) as usize;
        let mut marked = 0;
        let mut idx = prefix;
        while idx < n && marked < conns {
            if states[idx] == PieceState::Pending {
                states[idx] = PieceState::Downloading;
                marked += 1;
            }
            idx += 1;
        }
        // If the prefix reaches the first unset piece but bits are scattered (parallel downloads
        // already completed later pieces), mark pending pieces around the middle gap too.
        if marked == 0 {
            if let Some(pos) = states.iter().position(|s| *s == PieceState::Pending) {
                for s in states.iter_mut().skip(pos).take(conns) {
                    if *s == PieceState::Pending {
                        *s = PieceState::Downloading;
                    }
                }
            }
        }
    }
    states
}

// ---------------------------------------------------------------------------
// Error-code mapping
// ---------------------------------------------------------------------------

/// Localisation key for a known aria2 exit/error code.
pub fn error_code_key(code: u32) -> Option<&'static str> {
    Some(match code {
        1 => "未知錯誤",
        2 => "逾時",
        3 => "找不到資源（HTTP 404 或檔案不存在）",
        4 => "找不到資源（已達最大重試次數）",
        5 => "下載速度過慢，aria2 已停止下載",
        6 => "網路問題（無法連線或連線中斷）",
        7 => "伺服器回應不完整",
        8 => "伺服器不支援續傳",
        9 => "磁碟空間不足",
        10 => "檔案大小超出限制",
        11 => "未啟用續傳",
        12 => "檔案已存在或無法續傳",
        13 => "檔案已存在",
        14 => "無法重新命名檔案",
        15 => "無法開啟現有檔案",
        16 => "無法建立檔案",
        17 => "檔案 I/O 錯誤",
        18 => "無法建立目錄",
        19 => "DNS 解析失敗（無法解析主機名稱）",
        20 => "無法啟動 RPC 伺服器",
        21 => "FTP 指令錯誤",
        22 => "HTTP 回應錯誤",
        23 => "重新導向次數過多",
        24 => "HTTP 認證失敗",
        25 => "無法解析 FTP 回應",
        26 => "Torrent 檔案損毀或無法載入",
        27 => "Magnet 連結無效或無法取得中繼資料",
        28 => "選項設定錯誤",
        29 => "HTTP 標頭錯誤",
        30 => "aria2 RPC 錯誤",
        31 => "無法保留磁碟空間",
        32 => "校驗失敗（檔案內容與校驗碼不符）",
        _ => return None,
    })
}

/// Every known error code (for the i18n completeness test).
pub const ALL_ERROR_CODES: &[u32] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32,
];

/// Localised message for an aria2 error code; unknown codes fall back to aria2's own message.
pub fn describe_error(code: u32, aria2_message: &str) -> String {
    let msg = aria2_message.trim();
    // Code 1 ("unknown error") carries the real cause in aria2's message; translate the common
    // network/timeout causes so connection failures still show a localised message.
    if code == 1 {
        let lower = msg.to_ascii_lowercase();
        if lower.contains("network problem") || lower.contains("connection") {
            return t("網路問題（無法連線或連線中斷）").to_string();
        }
        if lower.contains("timeout") || lower.contains("timed out") {
            return t("逾時").to_string();
        }
    } else if code > 1 {
        if let Some(key) = error_code_key(code) {
            return t(key).to_string();
        }
    }
    if !msg.is_empty() {
        if code > 1 {
            tf("錯誤碼 {}：{}", &[&code.to_string(), msg])
        } else {
            msg.to_string()
        }
    } else if code != 0 {
        tf("錯誤碼 {}", &[&code.to_string()])
    } else {
        String::new()
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC framing
// ---------------------------------------------------------------------------

/// Build a JSON-RPC 2.0 request string. `params` is the JSON array *after* the token argument.
pub fn rpc_request(id: u64, method: &str, token: &str, params: Value) -> String {
    let mut full: Vec<Value> = vec![Value::String(format!("token:{token}"))];
    if let Value::Array(items) = params {
        full.extend(items);
    }
    json!({
        "jsonrpc": "2.0",
        "id": id.to_string(),
        "method": method,
        "params": full,
    })
    .to_string()
}

#[derive(Clone, Debug)]
pub enum RpcError {
    /// aria2 returned a JSON-RPC error object.
    Remote { code: i64, message: String },
    /// Transport / decoding failure (aria2 not reachable, bad JSON, ...).
    Transport(String),
}

impl RpcError {
    pub fn message(&self) -> String {
        match self {
            RpcError::Remote { code, message } => format!("{message} ({code})"),
            RpcError::Transport(m) => m.clone(),
        }
    }
    pub fn is_transport(&self) -> bool {
        matches!(self, RpcError::Transport(_))
    }
}

/// Parse a JSON-RPC response body into its `result` value or an error.
pub fn parse_rpc_response(body: &str) -> Result<Value, RpcError> {
    let v: Value =
        serde_json::from_str(body).map_err(|e| RpcError::Transport(format!("invalid JSON: {e}")))?;
    if let Some(err) = v.get("error") {
        let code = err.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
        let message = err
            .get("message")
            .and_then(|m| m.as_str())
            .unwrap_or("unknown error")
            .to_string();
        return Err(RpcError::Remote { code, message });
    }
    match v.get("result") {
        Some(r) => Ok(r.clone()),
        None => Err(RpcError::Transport("missing result".into())),
    }
}

// ---------------------------------------------------------------------------
// Blocking HTTP client (localhost only)
// ---------------------------------------------------------------------------

pub struct RpcClient {
    pub url: String,
    pub token: String,
    agent: ureq::Agent,
    next_id: AtomicU64,
}

impl RpcClient {
    pub fn new(port: u16, token: &str) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(900))
            .timeout_read(Duration::from_secs(6))
            .timeout_write(Duration::from_secs(4))
            .build();
        RpcClient {
            url: format!("http://127.0.0.1:{port}/jsonrpc"),
            token: token.to_string(),
            agent,
            next_id: AtomicU64::new(1),
        }
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.call_timeout(method, params, None)
    }

    /// Send one JSON-RPC call. `timeout` overrides the per-request total timeout in milliseconds
    /// (used for shutdown so quitting never hangs when aria2 already died).
    pub fn call_timeout(
        &self,
        method: &str,
        params: Value,
        timeout_ms: Option<u64>,
    ) -> Result<Value, RpcError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let body = rpc_request(id, method, &self.token, params);
        let mut req = self
            .agent
            .post(&self.url)
            .set("Content-Type", "application/json");
        if let Some(ms) = timeout_ms {
            req = req.timeout(Duration::from_millis(ms));
        }
        let resp = match req.send_string(&body) {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(e) => return Err(RpcError::Transport(e.to_string())),
        };
        let text = resp
            .into_string()
            .map_err(|e| RpcError::Transport(e.to_string()))?;
        parse_rpc_response(&text)
    }
}

// ---------------------------------------------------------------------------
// Source/name helpers
// ---------------------------------------------------------------------------

/// Minimal percent-decoding for display names (UTF-8 aware).
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (
                (b[i + 1] as char).to_digit(16),
                (b[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Last path segment of a URL without query/fragment, percent-decoded.
pub fn url_file_name(url: &str) -> String {
    let no_frag = url.split('#').next().unwrap_or(url);
    let no_query = no_frag.split('?').next().unwrap_or(no_frag);
    let trimmed = no_query.trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or("");
    let decoded = percent_decode(name);
    decoded.replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
}

/// Display name for a magnet link: `dn` parameter, otherwise a generic placeholder.
pub fn magnet_display_name(uri: &str) -> String {
    if let Some(rest) = uri.strip_prefix("magnet:?") {
        for part in rest.split('&') {
            if let Some(v) = part.strip_prefix("dn=") {
                let name = percent_decode(&v.replace('+', " "));
                let name = name.trim().to_string();
                if !name.is_empty() {
                    return name;
                }
            }
        }
    }
    t("Magnet 中繼資料").to_string()
}

/// Derive a sensible initial display name for any supported source.
pub fn initial_name(uri: &str) -> String {
    let u = uri.trim();
    if u.starts_with("magnet:") {
        return magnet_display_name(u);
    }
    let lower = u.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("ftp://") {
        // A URL that only names a host (no file path) has no usable file name.
        let after_scheme = u.split_once("://").map(|(_, r)| r).unwrap_or("");
        let before_query = after_scheme.split(['?', '#']).next().unwrap_or("");
        let path_part = before_query.split_once('/').map(|(_, p)| p).unwrap_or("");
        if path_part.trim_matches('/').is_empty() {
            return t("未知檔案").to_string();
        }
        let name = url_file_name(u);
        if !name.is_empty() && name != ".." && name != "." {
            return name;
        }
    }
    t("未知檔案").to_string()
}

// ---------------------------------------------------------------------------
// Options
// ---------------------------------------------------------------------------

/// Per-task aria2 options, persisted with the task.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct TaskOptions {
    #[serde(default)]
    pub split: Option<u32>,
    #[serde(default)]
    pub max_conn: Option<u32>,
    #[serde(default)]
    pub referer: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub http_user: String,
    #[serde(default)]
    pub http_passwd: String,
    /// Bytes per second; 0 = unlimited.
    #[serde(default)]
    pub max_download_limit: u64,
    /// e.g. `sha-256=<hex>`; empty = none.
    #[serde(default)]
    pub checksum: String,
    #[serde(default)]
    pub seed_ratio: Option<f64>,
    /// Minutes; `None` = aria2 default.
    #[serde(default)]
    pub seed_time: Option<u32>,
    #[serde(default)]
    pub follow_torrent: Option<bool>,
    #[serde(default)]
    pub bt_save_metadata: Option<bool>,
    #[serde(default)]
    pub bt_load_saved_metadata: Option<bool>,
}

impl TaskOptions {
    /// Build the aria2 `options` map for addUri/addTorrent/addMetalink.
    pub fn to_aria2_map(&self, dir: &str, out: &str, pause: bool) -> Map<String, Value> {
        let mut m = Map::new();
        if !dir.trim().is_empty() {
            m.insert("dir".into(), Value::String(dir.trim().to_string()));
        }
        if !out.trim().is_empty() {
            m.insert("out".into(), Value::String(out.trim().to_string()));
        }
        if let Some(s) = self.split {
            m.insert("split".into(), Value::String(s.clamp(1, 16).to_string()));
        }
        if let Some(c) = self.max_conn {
            m.insert(
                "max-connection-per-server".into(),
                Value::String(c.clamp(1, 16).to_string()),
            );
        }
        if self.max_download_limit > 0 {
            m.insert(
                "max-download-limit".into(),
                Value::String(self.max_download_limit.to_string()),
            );
        }
        if !self.referer.trim().is_empty() {
            m.insert("referer".into(), Value::String(self.referer.trim().to_string()));
        }
        if !self.user_agent.trim().is_empty() {
            m.insert("user-agent".into(), Value::String(self.user_agent.trim().to_string()));
        }
        if !self.http_user.is_empty() {
            m.insert("http-user".into(), Value::String(self.http_user.clone()));
        }
        if !self.http_passwd.is_empty() {
            m.insert("http-passwd".into(), Value::String(self.http_passwd.clone()));
        }
        let headers: Vec<Value> = self
            .headers
            .iter()
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
            .map(|h| Value::String(h.to_string()))
            .collect();
        if !headers.is_empty() {
            m.insert("header".into(), Value::Array(headers));
        }
        if !self.checksum.trim().is_empty() && self.checksum.trim() != "none" {
            m.insert("checksum".into(), Value::String(self.checksum.trim().to_string()));
        }
        if let Some(r) = self.seed_ratio {
            m.insert("seed-ratio".into(), Value::String(format!("{r:.2}")));
        }
        if let Some(s) = self.seed_time {
            m.insert("seed-time".into(), Value::String(s.to_string()));
        }
        if let Some(b) = self.follow_torrent {
            m.insert("follow-torrent".into(), Value::String(b.to_string()));
        }
        if let Some(b) = self.bt_save_metadata {
            m.insert("bt-save-metadata".into(), Value::String(b.to_string()));
        }
        if let Some(b) = self.bt_load_saved_metadata {
            m.insert("bt-load-saved-metadata".into(), Value::String(b.to_string()));
        }
        if pause {
            m.insert("pause".into(), Value::String("true".into()));
        } else {
            m.insert("pause".into(), Value::String("false".into()));
        }
        m
    }
}

/// Options accepted by `aria2.changeOption` for a live task (speed limit, split, connections).
pub fn change_option_map(
    max_download_limit: Option<u64>,
    split: Option<u32>,
    max_conn: Option<u32>,
) -> Map<String, Value> {
    let mut m = Map::new();
    if let Some(l) = max_download_limit {
        m.insert("max-download-limit".into(), Value::String(l.to_string()));
    }
    if let Some(s) = split {
        m.insert("split".into(), Value::String(s.clamp(1, 16).to_string()));
    }
    if let Some(c) = max_conn {
        m.insert(
            "max-connection-per-server".into(),
            Value::String(c.clamp(1, 16).to_string()),
        );
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_framing_is_json_rpc_2_with_token_first() {
        let s = rpc_request(7, "aria2.addUri", "sec", json!([["http://x/f"], {"out": "f"}]));
        let v: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], "7");
        assert_eq!(v["method"], "aria2.addUri");
        assert_eq!(v["params"][0], "token:sec");
        assert_eq!(v["params"][1][0], "http://x/f");
        assert_eq!(v["params"][2]["out"], "f");
    }

    #[test]
    fn parses_result_and_error_responses() {
        let ok = parse_rpc_response(r#"{"id":"1","jsonrpc":"2.0","result":"gid123"}"#).unwrap();
        assert_eq!(ok, json!("gid123"));
        let err = parse_rpc_response(
            r#"{"id":"1","jsonrpc":"2.0","error":{"code":1,"message":"Unauthorized"}}"#,
        )
        .unwrap_err();
        match err {
            RpcError::Remote { code, message } => {
                assert_eq!(code, 1);
                assert_eq!(message, "Unauthorized");
            }
            _ => panic!("expected remote error"),
        }
        assert!(parse_rpc_response("not json").unwrap_err().is_transport());
        assert!(parse_rpc_response(r#"{"id":"1"}"#).unwrap_err().is_transport());
    }

    #[test]
    fn status_json_deserialises_all_fields() {
        let raw = r#"{
            "gid":"2089b05ecca3d829","status":"active",
            "totalLength":"104857600","completedLength":"52428800","downloadSpeed":"1048576",
            "uploadSpeed":"0","connections":"4","numPieces":"100","pieceLength":"1048576",
            "bitfield":"0xffffffffffffffffffffffffffffffffffffffffffffffff","dir":"C:\\dl",
            "files":[{"index":"1","path":"C:\\dl\\file.bin","length":"104857600","completedLength":"52428800","selected":"true",
                      "uris":[{"uri":"http://example.com/file.bin","status":"used"}]}],
            "errorCode":"0","errorMessage":"","followedBy":[],"infoHash":"","bittorrent":{"name":"file.bin"}
        }"#;
        let st: Aria2Status = serde_json::from_str(raw).unwrap();
        assert_eq!(st.gid, "2089b05ecca3d829");
        assert_eq!(st.status, "active");
        assert_eq!(st.total(), 104857600);
        assert_eq!(st.completed(), 52428800);
        assert_eq!(st.speed(), 1048576);
        assert_eq!(st.connections(), 4);
        assert_eq!(st.pieces(), 100);
        assert_eq!(st.primary_file().unwrap().path, "C:\\dl\\file.bin");
        assert_eq!(st.first_uri().unwrap(), "http://example.com/file.bin");
        assert_eq!(st.bt_name(), "file.bin");
        assert!(st.followed_by.is_empty());
    }

    #[test]
    fn followed_by_and_error_fields_parse() {
        let raw = r#"{
            "gid":"meta1","status":"complete","followedBy":["real2"],
            "errorCode":"12","errorMessage":"file already exists"
        }"#;
        let st: Aria2Status = serde_json::from_str(raw).unwrap();
        assert_eq!(st.followed_by, vec!["real2".to_string()]);
        assert_eq!(st.error_code(), 12);
        assert_eq!(st.error_message.as_deref(), Some("file already exists"));
        // Missing optional fields must not break parsing.
        let minimal: Aria2Status = serde_json::from_str(r#"{"gid":"g","status":"paused"}"#).unwrap();
        assert_eq!(minimal.total(), 0);
        assert!(minimal.files.is_empty());
    }

    #[test]
    fn bitfield_decodes_msb_first() {
        assert_eq!(
            bitfield_bits("0xf0", 8),
            vec![true, true, true, true, false, false, false, false]
        );
        assert_eq!(
            bitfield_bits("0xff", 4),
            vec![true, true, true, true],
            "extra bits beyond num_pieces are dropped"
        );
        assert_eq!(bitfield_bits("80", 8), vec![true, false, false, false, false, false, false, false]);
        assert_eq!(bitfield_bits("", 3), vec![false, false, false]);
        assert_eq!(bitfield_bits("ff", 10).len(), 10);
        assert_eq!(bitfield_bits("ff", 10)[9], false);
    }

    #[test]
    fn piece_states_marks_downloading_frontier() {
        // 8 pieces, first two done, 2 connections => pieces 2,3 downloading.
        let s = piece_states("c0", 8, true, 2, 2 * 1024, 8 * 1024);
        assert_eq!(s[0], PieceState::Done);
        assert_eq!(s[1], PieceState::Done);
        assert_eq!(s[2], PieceState::Downloading);
        assert_eq!(s[3], PieceState::Downloading);
        assert_eq!(s[4], PieceState::Pending);
        // Paused: no downloading marks.
        let p = piece_states("c0", 8, false, 4, 2 * 1024, 8 * 1024);
        assert!(p.iter().all(|x| *x != PieceState::Downloading));
        // Completed: everything done.
        let c = piece_states("ff", 8, false, 4, 8 * 1024, 8 * 1024);
        assert!(c.iter().all(|x| *x == PieceState::Done));
    }

    #[test]
    fn error_codes_map_to_localised_keys() {
        let _lang_guard = crate::i18n::TEST_LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for code in [3u32, 5, 6, 8, 9, 12, 13, 16, 17, 18, 19, 22, 23, 24, 26, 27, 28, 30, 32] {
            let key = error_code_key(code).unwrap_or_else(|| panic!("no key for {code}"));
            assert!(!key.is_empty());
            assert_eq!(crate::i18n::t(key), key, "zh-TW key must be its own translation");
        }
        assert!(error_code_key(999).is_none());
        let d = describe_error(3, "Resource not found");
        assert_eq!(d, t("找不到資源（HTTP 404 或檔案不存在）"));
        let u = describe_error(999, "Something odd");
        assert!(u.contains("Something odd") && u.contains("999"));
        assert_eq!(describe_error(0, "raw message"), "raw message");
        // aria2 reports connection-refused as code 1 + "Network problem has occurred...".
        assert_eq!(
            describe_error(1, "Network problem has occurred. cause:No connection could be made"),
            t("網路問題（無法連線或連線中斷）")
        );
        assert_eq!(describe_error(1, "timeout occurred"), t("逾時"));
        assert_eq!(describe_error(1, "strange failure"), "strange failure");
    }

    #[test]
    fn option_map_contains_expected_aria2_names() {
        let o = TaskOptions {
            split: Some(8),
            max_conn: Some(4),
            referer: "http://ref/".into(),
            user_agent: "UA/1".into(),
            headers: vec!["Cookie: a=b".into(), "  ".into()],
            http_user: "u".into(),
            http_passwd: "p".into(),
            max_download_limit: 65536,
            checksum: "sha-256=abcd".into(),
            seed_ratio: Some(1.5),
            seed_time: Some(30),
            follow_torrent: Some(true),
            bt_save_metadata: Some(true),
            bt_load_saved_metadata: Some(false),
        };
        let m = o.to_aria2_map("C:\\dl", "x.bin", true);
        assert_eq!(m["dir"], "C:\\dl");
        assert_eq!(m["out"], "x.bin");
        assert_eq!(m["split"], "8");
        assert_eq!(m["max-connection-per-server"], "4");
        assert_eq!(m["referer"], "http://ref/");
        assert_eq!(m["user-agent"], "UA/1");
        assert_eq!(m["header"], json!(["Cookie: a=b"]));
        assert_eq!(m["http-user"], "u");
        assert_eq!(m["http-passwd"], "p");
        assert_eq!(m["max-download-limit"], "65536");
        assert_eq!(m["checksum"], "sha-256=abcd");
        assert_eq!(m["seed-ratio"], "1.50");
        assert_eq!(m["seed-time"], "30");
        assert_eq!(m["follow-torrent"], "true");
        assert_eq!(m["bt-save-metadata"], "true");
        assert_eq!(m["bt-load-saved-metadata"], "false");
        assert_eq!(m["pause"], "true");
        let empty = TaskOptions::default().to_aria2_map("", "", false);
        assert_eq!(empty["pause"], "false");
        assert!(!empty.contains_key("out"));
        assert!(!empty.contains_key("split"));
        assert!(!empty.contains_key("checksum"));
    }

    #[test]
    fn change_option_map_clamps_and_formats() {
        let m = change_option_map(Some(0), Some(99), Some(0));
        assert_eq!(m["max-download-limit"], "0");
        assert_eq!(m["split"], "16");
        assert_eq!(m["max-connection-per-server"], "1");
        assert!(change_option_map(None, None, None).is_empty());
    }

    #[test]
    fn names_from_urls_and_magnets() {
        assert_eq!(url_file_name("http://h/a/b%20c.zip?x=1#f"), "b c.zip");
        assert_eq!(initial_name("https://example.com/files/movie.mkv?token=1"), "movie.mkv");
        assert_eq!(
            magnet_display_name("magnet:?xt=urn:btih:ABC&dn=My%20File&tr=x"),
            "My File"
        );
        assert_eq!(initial_name("magnet:?xt=urn:btih:ABC"), t("Magnet 中繼資料"));
        assert_eq!(initial_name("http://example.com/"), t("未知檔案"));
    }
}
