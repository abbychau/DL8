//! OLE drop target (`IDropTarget`) so links and text dragged from browsers (Chrome, Edge,
//! Firefox) — not just files from Explorer — can be dropped onto the main window and the
//! floating window. Handles `text/uri-list`, `UniformResourceLocatorW`, `text/x-moz-url`,
//! `CF_UNICODETEXT`, `CF_TEXT`, `HTML Format`, `text/html` and `CF_HDROP`.
//!
//! `DragAcceptFiles` / `WM_DROPFILES` alone only works for shell file drops (`CF_HDROP`); a link
//! dragged from Chrome arrives as an OLE data object with text/URL formats instead.

use std::sync::Mutex;

use windows::core::{implement, w, Ref, Result};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{
    IDataObject, DVASPECT_CONTENT, FORMATETC, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    CF_TEXT, CF_UNICODETEXT, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

const MAX_DATA_BYTES: usize = 16 * 1024 * 1024;

fn registered_format(name: windows::core::PCWSTR) -> u16 {
    unsafe { RegisterClipboardFormatW(name) as u16 }
}

fn formatetc(cf: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: cf,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Copy the bytes of an HGLOBAL-backed clipboard format. Returns `None` when the format is not
/// offered or uses a different storage medium.
fn get_hglobal_bytes(data: &IDataObject, cf: u16) -> Option<Vec<u8>> {
    if cf == 0 {
        return None;
    }
    unsafe {
        let mut stg: STGMEDIUM = data.GetData(&formatetc(cf)).ok()?;
        if stg.tymed != TYMED_HGLOBAL.0 as u32 {
            ReleaseStgMedium(&mut stg);
            return None;
        }
        let h = stg.u.hGlobal;
        let size = GlobalSize(h);
        let mut out = None;
        if size > 0 && size <= MAX_DATA_BYTES {
            let ptr = GlobalLock(h) as *const u8;
            if !ptr.is_null() {
                out = Some(std::slice::from_raw_parts(ptr, size).to_vec());
                let _ = GlobalUnlock(h);
            }
        }
        ReleaseStgMedium(&mut stg);
        out
    }
}

/// File paths from `CF_HDROP` (Explorer drags — `.torrent`, `.metalink`, `.url`, `.txt`, …).
fn extract_hdrop(data: &IDataObject) -> Vec<String> {
    let mut paths = Vec::new();
    unsafe {
        let Ok(mut stg): std::result::Result<STGMEDIUM, _> = data.GetData(&formatetc(CF_HDROP.0)) else {
            return paths;
        };
        if stg.tymed == TYMED_HGLOBAL.0 as u32 {
            let hdrop = HDROP(stg.u.hGlobal.0);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                let n = DragQueryFileW(hdrop, i, Some(&mut buf));
                if n > 0 {
                    buf.truncate(n as usize);
                    paths.push(String::from_utf16_lossy(&buf));
                }
            }
        }
        ReleaseStgMedium(&mut stg);
    }
    paths
}

fn utf16_bytes_to_string(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&c| c != 0)
        .collect();
    let s = String::from_utf16_lossy(&units);
    s.trim_start_matches('\u{feff}').to_string()
}

fn ansi_or_utf8(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let slice = &bytes[..end];
    match std::str::from_utf8(slice) {
        Ok(s) => s.to_string(),
        Err(_) => String::from_utf8_lossy(slice).into_owned(),
    }
}

fn push_url_lines(text: &str, out: &mut Vec<String>) {
    for line in text.lines() {
        let l = line.trim().trim_matches('\u{feff}').trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let l = l.trim_matches(|c| c == '<' || c == '>' || c == '"' || c == '\'');
        let lower = l.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("ftp://")
            || lower.starts_with("magnet:")
        {
            out.push(l.to_string());
        }
    }
}

/// Extract the first URL-like value from an HTML fragment (`href="…"` or `src="…"`).
fn html_first_url(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    for attr in ["href=", "src="] {
        let mut from = 0usize;
        while let Some(rel) = lower[from..].find(attr) {
            let mut i = from + rel + attr.len();
            let bytes = html.as_bytes();
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() {
                break;
            }
            let quote = bytes[i];
            let (start, end) = if quote == b'"' || quote == b'\'' {
                let start = i + 1;
                let Some(q) = html[start..].find(quote as char) else { break };
                (start, start + q)
            } else {
                let start = i;
                let end = html[start..]
                    .find(|c: char| c.is_ascii_whitespace() || c == '>')
                    .map(|n| start + n)
                    .unwrap_or(html.len());
                (start, end)
            };
            if start < end && end <= html.len() {
                let mut raw = html[start..end].replace("&amp;", "&").replace("&quot;", "\"");
                raw = raw.trim().to_string();
                let lower_url = raw.to_ascii_lowercase();
                if lower_url.starts_with("http://")
                    || lower_url.starts_with("https://")
                    || lower_url.starts_with("ftp://")
                    || lower_url.starts_with("magnet:")
                {
                    return Some(raw);
                }
            }
            from = end.max(from + rel + attr.len());
            if from >= lower.len() {
                break;
            }
        }
    }
    None
}

/// Extract URLs / file paths from an OLE data object. Text and URL formats take priority over
/// `CF_HDROP` so dragging a link from Chrome is treated as a URL, not as a virtual file.
fn extract_items(data: &IDataObject) -> Vec<String> {
    // 1. text/uri-list (RFC 2483): one URI per line, lines starting with # are comments.
    let f_uri_list = registered_format(w!("text/uri-list"));
    if let Some(bytes) = get_hglobal_bytes(data, f_uri_list) {
        let mut out = Vec::new();
        push_url_lines(&String::from_utf8_lossy(&bytes), &mut out);
        if !out.is_empty() {
            return out;
        }
    }

    // 2. UniformResourceLocatorW (Windows shell link format).
    let f_url_w = registered_format(w!("UniformResourceLocatorW"));
    if let Some(bytes) = get_hglobal_bytes(data, f_url_w) {
        let mut out = Vec::new();
        push_url_lines(&utf16_bytes_to_string(&bytes), &mut out);
        if !out.is_empty() {
            return out;
        }
    }

    // 3. Firefox's text/x-moz-url: UTF-16LE "URL\nTitle".
    let f_moz_url = registered_format(w!("text/x-moz-url"));
    if let Some(bytes) = get_hglobal_bytes(data, f_moz_url) {
        let text = utf16_bytes_to_string(&bytes);
        let mut out = Vec::new();
        if let Some(first) = text.lines().next() {
            push_url_lines(first, &mut out);
        }
        if !out.is_empty() {
            return out;
        }
    }

    // 4. CF_UNICODETEXT (Chrome/Edge link and address-bar drags, selected text links).
    if let Some(bytes) = get_hglobal_bytes(data, CF_UNICODETEXT.0) {
        let mut out = Vec::new();
        push_url_lines(&utf16_bytes_to_string(&bytes), &mut out);
        if !out.is_empty() {
            return out;
        }
    }

    // 5. UniformResourceLocator (ANSI shell format).
    let f_url_a = registered_format(w!("UniformResourceLocator"));
    if let Some(bytes) = get_hglobal_bytes(data, f_url_a) {
        let mut out = Vec::new();
        push_url_lines(&ansi_or_utf8(&bytes), &mut out);
        if !out.is_empty() {
            return out;
        }
    }

    // 6. CF_TEXT / text/plain (UTF-8 or ANSI bytes).
    for cf in [CF_TEXT.0, registered_format(w!("text/plain"))] {
        if let Some(bytes) = get_hglobal_bytes(data, cf) {
            let mut out = Vec::new();
            push_url_lines(&ansi_or_utf8(&bytes), &mut out);
            if !out.is_empty() {
                return out;
            }
        }
    }

    // 7. Files dropped from Explorer (CF_HDROP).
    let paths = extract_hdrop(data);
    if !paths.is_empty() {
        return paths;
    }

    // 8. HTML fallbacks (e.g. dragging a linked image whose URL is only in href/src).
    for name in [w!("HTML Format"), w!("text/html")] {
        let cf = registered_format(name);
        if let Some(bytes) = get_hglobal_bytes(data, cf) {
            let text = String::from_utf8_lossy(&bytes);
            if let Some(url) = html_first_url(&text) {
                return vec![url];
            }
        }
    }

    Vec::new()
}

fn dbg_log(msg: &str) {
    if std::env::var_os("DL8_DROP_LOG").is_none() {
        return;
    }
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(std::env::var_os("DL8_DROP_LOG").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("dl8_ole_drop.log")))
    {
        let _ = writeln!(f, "{:?} {}", std::time::SystemTime::now(), msg);
    }
}

#[implement(IDropTarget)]
struct Dl8DropTarget {
    items: Mutex<Vec<String>>,
}

impl Dl8DropTarget {
    fn new() -> Self {
        Self { items: Mutex::new(Vec::new()) }
    }
}

impl IDropTarget_Impl for Dl8DropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let items = pdataobj.as_ref().map(extract_items).unwrap_or_default();
        dbg_log(&format!("DragEnter items={:?}", items));
        let ok = !items.is_empty();
        if let Ok(mut guard) = self.items.lock() {
            *guard = items;
        }
        unsafe {
            if !pdweffect.is_null() {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        Ok(())
    }

    fn DragOver(
        &self,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let ok = self.items.lock().map(|g| !g.is_empty()).unwrap_or(false);
        unsafe {
            if !pdweffect.is_null() {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if let Ok(mut guard) = self.items.lock() {
            guard.clear();
        }
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: Ref<'_, IDataObject>,
        _grfkeystate: MODIFIERKEYS_FLAGS,
        _pt: &POINTL,
        pdweffect: *mut DROPEFFECT,
    ) -> Result<()> {
        let mut items = self
            .items
            .lock()
            .map(|mut guard| std::mem::take(&mut *guard))
            .unwrap_or_default();
        if items.is_empty() {
            if let Some(data) = pdataobj.as_ref() {
                items = extract_items(data);
            }
        }
        let ok = !items.is_empty();
        dbg_log(&format!("Drop items={:?} ok={}", items, ok));
        if ok {
            crate::app::queue_external_items(items);
        }
        unsafe {
            if !pdweffect.is_null() {
                *pdweffect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE };
            }
        }
        Ok(())
    }
}

/// Register an OLE drop target on `hwnd`. Keep the returned interface alive until `revoke`.
pub fn register(hwnd: HWND) -> Option<IDropTarget> {
    if hwnd.0.is_null() {
        return None;
    }
    let target: IDropTarget = Dl8DropTarget::new().into();
    let res = unsafe { RegisterDragDrop(hwnd, &target) };
    dbg_log(&format!("RegisterDragDrop hwnd={:?} res={:?}", hwnd.0, res));
    match res {
        Ok(()) => Some(target),
        Err(_) => None,
    }
}

/// Unregister the OLE drop target before the window is destroyed.
pub fn revoke(hwnd: HWND) {
    if !hwnd.0.is_null() {
        unsafe {
            let _ = RevokeDragDrop(hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list_ignores_comments_and_non_urls() {
        let text = "# comment\r\nhttps://example.com/a?x=1\r\nftp://example.com/file.bin\r\nnot a url\r\n";
        let mut out = Vec::new();
        push_url_lines(text, &mut out);
        assert_eq!(out, vec!["https://example.com/a?x=1", "ftp://example.com/file.bin"]);
    }

    #[test]
    fn text_extraction_accepts_magnet_and_unicode_bom() {
        let mut out = Vec::new();
        push_url_lines("\u{feff}magnet:?xt=urn:btih:abc&dn=Test\r\n<http://example.com/x>\r\n", &mut out);
        assert_eq!(out, vec!["magnet:?xt=urn:btih:abc&dn=Test", "http://example.com/x"]);
    }

    #[test]
    fn utf16_bytes_stop_at_nul() {
        let mut bytes = Vec::new();
        for u in "https://example.com/路徑".encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(&[0x41, 0x00]);
        assert_eq!(utf16_bytes_to_string(&bytes), "https://example.com/路徑");
    }

    #[test]
    fn html_fallback_finds_href_and_src() {
        assert_eq!(
            html_first_url(r#"<a href="https://example.com/a?x=1&amp;y=2">x</a>"#),
            Some("https://example.com/a?x=1&y=2".to_string())
        );
        assert_eq!(
            html_first_url(r#"<img src='http://127.0.0.1:8799/pic.png' alt="">"#),
            Some("http://127.0.0.1:8799/pic.png".to_string())
        );
        assert_eq!(html_first_url("<p>no links here</p>"), None);
    }
}
