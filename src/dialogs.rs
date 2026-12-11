//! Native file dialogs (Windows only). Used for bookmark import/export so
//! web content never handles file paths or file contents.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::{
    core::{w, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::HWND,
        System::Com::CoTaskMemFree,
        UI::Controls::Dialogs::{
            GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
            OFN_OVERWRITEPROMPT, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        },
        UI::Shell::{
            SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
            BROWSEINFOW,
        },
    },
};

/// Build a double-NUL-terminated filter: `<description>\0<pattern>\0\0`.
fn make_filter(description: &str, pattern: &str) -> Vec<u16> {
    let mut f: Vec<u16> = description.encode_utf16().filter(|&c| c != 0).collect();
    f.push(0);
    f.extend(pattern.encode_utf16().filter(|&c| c != 0));
    f.push(0);
    f.push(0);
    f
}

fn run(
    owner: HWND,
    title: &str,
    filter_desc: &str,
    pattern: &str,
    default_ext: PCWSTR,
    initial_name: &str,
    save: bool,
) -> Option<PathBuf> {
    let mut file = vec![0u16; 32_768];
    for (slot, c) in file.iter_mut().zip(initial_name.encode_utf16()) {
        *slot = c;
    }
    let filter = make_filter(filter_desc, pattern);
    let title_w = HSTRING::from(title);

    let flags = if save {
        OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    } else {
        OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR
    };
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: PCWSTR(title_w.as_ptr()),
        lpstrDefExt: default_ext,
        Flags: flags,
        ..Default::default()
    };
    // SAFETY: `ofn` and the buffers it points to (`file`, `filter`, `title_w`)
    // outlive the call; nMaxFile matches the size of `file`.
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    }
    .as_bool();
    if !ok {
        return None; // cancelled (or error)
    }
    let len = file.iter().position(|&c| c == 0).unwrap_or(file.len());
    Some(PathBuf::from(OsString::from_wide(&file[..len])))
}

/// Ask the user for an existing HTML file to open.
pub fn pick_open_file(owner: HWND, title: &str, filter_desc: &str) -> Option<PathBuf> {
    run(
        owner,
        title,
        filter_desc,
        "*.html;*.htm",
        w!("html"),
        "",
        false,
    )
}

/// Ask the user where to save an HTML file.
pub fn pick_save_file(
    owner: HWND,
    title: &str,
    filter_desc: &str,
    default_name: &str,
) -> Option<PathBuf> {
    run(
        owner,
        title,
        filter_desc,
        "*.html;*.htm",
        w!("html"),
        default_name,
        true,
    )
}

/// Ask the user where to save a downloaded file (any file type). The name
/// keeps the extension it was given.
pub fn pick_save_any(
    owner: HWND,
    title: &str,
    filter_desc: &str,
    default_name: &str,
) -> Option<PathBuf> {
    run(
        owner,
        title,
        filter_desc,
        "*.*",
        PCWSTR::null(),
        default_name,
        true,
    )
}

/// Ask the user for an existing folder.
pub fn pick_folder(owner: HWND, title: &str) -> Option<PathBuf> {
    let title_w = HSTRING::from(title);
    let mut display = [0u16; 260];
    let info = BROWSEINFOW {
        hwndOwner: owner,
        pszDisplayName: PWSTR(display.as_mut_ptr()),
        lpszTitle: PCWSTR(title_w.as_ptr()),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        ..Default::default()
    };
    // SAFETY: `info` and the buffers it points to outlive the call. The
    // returned item-id list is freed with CoTaskMemFree after use.
    unsafe {
        let pidl = SHBrowseForFolderW(&info);
        if pidl.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, &mut path).as_bool();
        CoTaskMemFree(Some(pidl as *const std::ffi::c_void));
        if !ok {
            return None;
        }
        let len = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        Some(PathBuf::from(OsString::from_wide(&path[..len])))
    }
}
