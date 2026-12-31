//! Native shell helpers: clipboard, file/folder pickers, ShellExecute and Explorer reveal.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, ShellExecuteW,
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::i18n::{t, tf};
use crate::util::{strip_verbatim, wide, wide_no_nul};

fn pwstr_to_string_free(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    let s = unsafe { p.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(p.0 as *const c_void)) };
    s
}

fn item_path(item: &IShellItem) -> Option<PathBuf> {
    let p = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
    let s = pwstr_to_string_free(p);
    if s.is_empty() {
        None
    } else {
        Some(PathBuf::from(strip_verbatim(&s)))
    }
}

fn set_folder_on_open(dialog: &IFileOpenDialog, path: Option<&Path>) {
    let Some(path) = path else { return };
    let folder = if path.is_dir() {
        path.to_path_buf()
    } else {
        match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => return,
        }
    };
    if !folder.is_dir() {
        return;
    }
    let w = wide(&folder.to_string_lossy());
    unsafe {
        if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(w.as_ptr()), None) {
            let _ = dialog.SetFolder(&item);
        }
    }
}

/// Modern native folder picker.
pub fn pick_folder(owner: HWND, title: &str, initial_dir: Option<&Path>) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST);
        let tw = wide(title);
        let _ = dialog.SetTitle(PCWSTR(tw.as_ptr()));
        set_folder_on_open(&dialog, initial_dir);
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        item_path(&item)
    }
}

/// Modern native open-file dialog.
pub fn pick_file(
    owner: HWND,
    title: &str,
    filter_name: &str,
    filter_spec: &str,
    initial_dir: Option<&Path>,
) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dialog.GetOptions().unwrap_or_default();
        let _ = dialog.SetOptions(
            opts | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR,
        );
        let tw = wide(title);
        let _ = dialog.SetTitle(PCWSTR(tw.as_ptr()));
        let name_w = wide(filter_name);
        let spec_w = wide(filter_spec);
        let all_name = wide(t("所有檔案 (*.*)"));
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(name_w.as_ptr()),
                pszSpec: PCWSTR(spec_w.as_ptr()),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(all_name.as_ptr()),
                pszSpec: w!("*.*"),
            },
        ];
        let _ = dialog.SetFileTypes(&filters);
        set_folder_on_open(&dialog, initial_dir);
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        item_path(&item)
    }
}

/// Open a path with the user's default application.
pub fn shell_open(owner: HWND, path: &Path) -> Result<(), String> {
    let w = wide(&path.to_string_lossy());
    let result = unsafe {
        ShellExecuteW(Some(owner), w!("open"), PCWSTR(w.as_ptr()), None, None, SW_SHOWNORMAL)
    };
    if (result.0 as isize) <= 32 {
        Err(tf(
            "無法開啟「{}」（錯誤碼 {}）。",
            &[&path.display().to_string(), &(result.0 as isize).to_string()],
        ))
    } else {
        Ok(())
    }
}

/// Open a URL or local path with the default handler.
pub fn shell_open_text(owner: HWND, target: &str) -> Result<(), String> {
    let w = wide(target);
    let result = unsafe {
        ShellExecuteW(Some(owner), w!("open"), PCWSTR(w.as_ptr()), None, None, SW_SHOWNORMAL)
    };
    if (result.0 as isize) <= 32 {
        Err(tf("無法開啟「{}」（錯誤碼 {}）。", &[target, &(result.0 as isize).to_string()]))
    } else {
        Ok(())
    }
}

/// Show `path` in Explorer, selecting the file when it is a file (`explorer /select,"path"`).
pub fn reveal_in_explorer(owner: HWND, path: &Path) -> Result<(), String> {
    let p = PathBuf::from(strip_verbatim(&path.to_string_lossy()));
    if !p.exists() {
        // Fall back to the parent directory when the file is not there (yet).
        if let Some(parent) = p.parent() {
            if parent.is_dir() {
                return shell_open(owner, parent);
            }
        }
        return Err(tf("找不到資料夾或檔案：{}", &[&p.display().to_string()]));
    }
    if p.is_dir() {
        return shell_open(owner, &p);
    }
    let arg = format!("/select,\"{}\"", p.display());
    let verb = wide("open");
    let file = wide("explorer.exe");
    let params = wide(&arg);
    let result = unsafe {
        ShellExecuteW(
            Some(owner),
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(params.as_ptr()),
            None,
            SW_SHOWNORMAL,
        )
    };
    if (result.0 as isize) <= 32 {
        Err(tf("無法開啟檔案總管（錯誤碼 {}）。", &[&(result.0 as isize).to_string()]))
    } else {
        Ok(())
    }
}

/// Current clipboard sequence number (changes on every clipboard write).
pub fn clipboard_sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Read Unicode text from the clipboard, if present.
pub fn get_clipboard_text(owner: HWND) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_err() {
            return None;
        }
        OpenClipboard(Some(owner)).ok()?;
        let handle = match GetClipboardData(CF_UNICODETEXT.0 as u32) {
            Ok(h) if !h.0.is_null() => h,
            _ => {
                let _ = CloseClipboard();
                return None;
            }
        };
        let ptr = GlobalLock(HGLOBAL(handle.0));
        let text = if ptr.is_null() {
            None
        } else {
            let mut len = 0usize;
            let p = ptr as *const u16;
            while *p.add(len) != 0 && len < 16 * 1024 * 1024 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(p, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(HGLOBAL(handle.0));
            Some(s)
        };
        let _ = CloseClipboard();
        text
    }
}

/// Copy Unicode text to the clipboard.
pub fn set_clipboard_text(owner: HWND, text: &str) -> Result<(), String> {
    unsafe {
        OpenClipboard(Some(owner)).map_err(|_| t("無法開啟剪貼簿。").to_string())?;
        let _ = EmptyClipboard();
        let bytes = (text.encode_utf16().count() + 1) * 2;
        let hmem: HGLOBAL = match GlobalAlloc(GMEM_MOVEABLE, bytes) {
            Ok(h) => h,
            Err(_) => {
                let _ = CloseClipboard();
                return Err(t("無法配置剪貼簿記憶體。").to_string());
            }
        };
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            let _ = CloseClipboard();
            return Err(t("無法寫入剪貼簿。").to_string());
        }
        let w = wide_no_nul(text);
        let dst = ptr as *mut u16;
        std::ptr::copy_nonoverlapping(w.as_ptr(), dst, w.len());
        *dst.add(w.len()) = 0;
        let _ = GlobalUnlock(hmem);
        let res = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(hmem.0)));
        if res.is_err() {
            let _ = GlobalFree(Some(hmem));
        }
        let _ = CloseClipboard();
        res.map(|_| ())
            .map_err(|_| t("無法設定剪貼簿內容。").to_string())
    }
}

/// Read a local text file (URL list import) tolerating UTF-8 (with/without BOM) and UTF-16 LE/BE.
pub fn read_text_file_lossy(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| tf("無法讀取檔案：{}", &[&e.to_string()]))?;
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16_lossy(&units));
    }
    let s = String::from_utf8_lossy(&bytes).into_owned();
    Ok(s.trim_start_matches('\u{feff}').to_string())
}
