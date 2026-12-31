//! Embedded icon resources (compiled into the executable by `assets/dl8.rc`).

use windows::core::PCWSTR;
use windows::Win32::Foundation::HINSTANCE;
use windows::Win32::UI::Controls::{ImageList_Create, ImageList_Destroy, ImageList_ReplaceIcon, HIMAGELIST, ILC_COLOR32};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, LoadImageW, HICON, IMAGE_ICON, LR_DEFAULTCOLOR};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ResIcon {
    App,
    Add,
    Start,
    Pause,
    StartAll,
    PauseAll,
    Delete,
    Folder,
    Options,
    Refresh,
}

impl ResIcon {
    pub fn res_id(self) -> u16 {
        match self {
            ResIcon::App => 101,
            ResIcon::Add => 201,
            ResIcon::Start => 202,
            ResIcon::Pause => 203,
            ResIcon::StartAll => 204,
            ResIcon::PauseAll => 205,
            ResIcon::Delete => 206,
            ResIcon::Folder => 207,
            ResIcon::Options => 208,
            ResIcon::Refresh => 209,
        }
    }
}

/// Load an icon resource at the requested pixel size.
pub fn load_icon(hinst: HINSTANCE, icon: ResIcon, cx: i32, cy: i32) -> Option<HICON> {
    let name = PCWSTR(icon.res_id() as usize as *const u16);
    let h = unsafe { LoadImageW(Some(hinst), name, IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR) }.ok()?;
    let hicon = HICON(h.0);
    if hicon.0.is_null() {
        None
    } else {
        Some(hicon)
    }
}

/// Build an image list from embedded icon resources at `px` × `px`.
pub fn build_imagelist(hinst: HINSTANCE, px: i32, icons: &[ResIcon]) -> Option<HIMAGELIST> {
    let px = px.max(12);
    unsafe {
        let himl = ImageList_Create(px, px, ILC_COLOR32, icons.len() as i32, 1);
        if himl.0 == 0 {
            return None;
        }
        for icon in icons {
            if let Some(hicon) = load_icon(hinst, *icon, px, px) {
                ImageList_ReplaceIcon(himl, -1, hicon);
                let _ = DestroyIcon(hicon);
            }
        }
        Some(himl)
    }
}

pub fn destroy_imagelist(himl: HIMAGELIST) {
    if himl.0 != 0 {
        unsafe {
            let _ = ImageList_Destroy(Some(himl));
        }
    }
}
