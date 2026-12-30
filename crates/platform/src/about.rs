//! What a program calls itself, and texts that Windows keeps somewhere else.

use std::ffi::c_void;

use windows::{
    Win32::{
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        UI::Shell::SHLoadIndirectString,
    },
    core::HSTRING,
};

use crate::handle::from_wide;

/// "Google Chrome" for chrome.exe.
pub fn description(path: &str) -> Option<String> {
    texts(path, &["FileDescription"]).pop().flatten()
}

/// Texts of the version information, such as "OriginalFilename", in the same order.
pub fn texts(path: &str, names: &[&str]) -> Vec<Option<String>> {
    read(path, names).unwrap_or_else(|| vec![None; names.len()])
}

fn read(path: &str, names: &[&str]) -> Option<Vec<Option<String>>> {
    let name = HSTRING::from(path);
    // SAFETY: the buffer has the size that Windows asked for, and what is read from it stays inside and is copied.
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        if size == 0 || size > 1 << 20 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |what: &str| {
            let (mut found, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
            (VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(what), &raw mut found, &raw mut length).as_bool() && !found.is_null() && length > 0).then_some((found, length as usize))
        };
        let (languages, _) = query(r"\VarFileInfo\Translation").filter(|(_, length)| *length >= 4)?;
        let [language, page] = languages.cast::<[u16; 2]>().read_unaligned();
        Some(names.iter().map(|name| {
            let (text, length) = query(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"))?;
            let text = from_wide(std::slice::from_raw_parts(text.cast::<u16>(), length));
            (!text.trim().is_empty()).then(|| text.trim().to_owned())
        }).collect())
    }
}

/// Turns `@{Package?ms-resource://…}` into a name. Everything else stays as it is.
pub fn resolve(text: &str) -> Option<String> {
    if !text.starts_with('@') {
        return Some(text.to_owned());
    }
    let mut buffer = [0u16; 512];
    // SAFETY: the text outlives the call, and the buffer knows its length.
    unsafe { SHLoadIndirectString(&HSTRING::from(text), &mut buffer, None) }.ok()?;
    Some(from_wide(&buffer)).filter(|name| !name.is_empty())
}
