//! Lists folders. Files are never opened, only named, so nothing is locked and no program is started.

use std::{env, fs, io, os::windows::fs::MetadataExt, path::{Path, PathBuf}, sync::Mutex};

use residue_core::snapshot::{FileEntry, Folder};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch,
            FindFirstFileExW, FindNextFileW, GetDiskFreeSpaceExW, GetDriveTypeW, MOVEFILE_WRITE_THROUGH, MoveFileExW, WIN32_FIND_DATAW,
        },
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath},
    },
    core::HSTRING,
};

#[derive(Debug, Clone)]
pub struct Root {
    pub path: String,
    /// How many levels below the root are read. Personal folders are only looked at from the outside.
    pub depth: usize,
}

const EVERYTHING: usize = usize::MAX;

/// Where installers put files. Documents, pictures and other drives are left out on purpose.
pub fn usual_roots() -> Vec<Root> {
    let mut roots = Vec::new();
    let mut add = |variable: &str, below: &str, depth: usize| {
        if let Ok(folder) = env::var(variable) {
            roots.push(Root { path: format!("{folder}{below}"), depth });
        }
    };
    add("ProgramFiles", "", EVERYTHING);
    add("ProgramFiles(x86)", "", EVERYTHING);
    add("ProgramData", "", EVERYTHING);
    add("LOCALAPPDATA", "", EVERYTHING);
    add("LOCALAPPDATA", "Low", EVERYTHING);
    add("APPDATA", "", EVERYTHING);
    add("USERPROFILE", "", 0);
    add("USERPROFILE", r"\Desktop", 0);
    add("PUBLIC", r"\Desktop", 0);
    add("SystemDrive", r"\", 0);
    add("SystemRoot", "", 0);
    add("SystemRoot", r"\System32\drivers", 1);
    add("SystemRoot", r"\Fonts", 0);
    roots
}

/// The same in a machine that belongs to nobody, where everything of the user may be looked at.
pub fn roots_of_a_machine() -> Vec<Root> {
    let home = env::var("USERPROFILE").unwrap_or_default().to_lowercase();
    let mut roots = usual_roots();
    // One of them already covers all that is in it.
    roots.retain(|root| home.is_empty() || !format!(r"{}\", root.path.to_lowercase()).starts_with(&format!(r"{home}\")));
    for (variable, below, depth) in [("USERPROFILE", "", EVERYTHING), ("SystemRoot", r"\System32", 0), ("SystemRoot", r"\SysWOW64", 0), ("SystemRoot", r"\System32\Tasks", EVERYTHING), ("SystemRoot", r"\Temp", EVERYTHING)] {
        if let Ok(folder) = env::var(variable) {
            roots.push(Root { path: format!("{folder}{below}"), depth });
        }
    }
    roots
}

/// Returns the folders and the places that could not be read.
pub fn read(roots: &[Root]) -> (Vec<Folder>, Vec<String>) {
    let folders = Mutex::new(Vec::new());
    let unreadable = Mutex::new(Vec::new());
    rayon::scope(|scope| {
        for root in roots {
            let (folders, unreadable) = (&folders, &unreadable);
            scope.spawn(move |scope| visit(scope, root.path.trim_end_matches('\\').to_owned(), root.depth, folders, unreadable));
        }
    });
    (folders.into_inner().unwrap_or_default(), unreadable.into_inner().unwrap_or_default())
}

fn visit<'a>(scope: &rayon::Scope<'a>, path: String, depth: usize, folders: &'a Mutex<Vec<Folder>>, unreadable: &'a Mutex<Vec<String>>) {
    match list(&path) {
        Ok(found) => {
            if depth > 0 {
                for (entry, is_link) in &found {
                    // A link leads elsewhere, sometimes in a circle. What it points to is not part of this folder.
                    if entry.is_folder && !is_link {
                        let below = format!("{path}\\{}", entry.name);
                        scope.spawn(move |scope| visit(scope, below, depth - 1, folders, unreadable));
                    }
                }
            }
            crate::PROGRESS.fetch_add(found.len(), std::sync::atomic::Ordering::Relaxed);
            let entries = found.into_iter().map(|(entry, _)| entry).collect();
            folders.lock().unwrap().push(Folder { path, entries });
        }
        Err(error) if error.code() == ERROR_PATH_NOT_FOUND.to_hresult() || error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {}
        Err(_) => unreadable.lock().unwrap().push(path),
    }
}

fn list(path: &str) -> windows::core::Result<Vec<(FileEntry, bool)>> {
    // The prefix allows paths longer than 260 characters and turns off every kind of guessing about names.
    let pattern = HSTRING::from(format!(r"\\?\{path}\*"));
    let mut data = WIN32_FIND_DATAW::default();
    let mut found = Vec::new();
    // SAFETY: the pattern and the buffer outlive the calls, and the handle is closed below on every way out.
    unsafe {
        let handle = FindFirstFileExW(&pattern, FindExInfoBasic, (&raw mut data).cast(), FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH)?;
        loop {
            let length = data.cFileName.iter().position(|letter| *letter == 0).unwrap_or(data.cFileName.len());
            let name = String::from_utf16_lossy(&data.cFileName[..length]);
            if name != "." && name != ".." {
                let is_folder = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                let join = |high: u32, low: u32| (u64::from(high) << 32) | u64::from(low);
                found.push((
                    FileEntry {
                        name,
                        is_folder,
                        size: join(data.nFileSizeHigh, data.nFileSizeLow),
                        // The time of a folder changes with everything inside it, which is noticed anyway.
                        modified: if is_folder { 0 } else { join(data.ftLastWriteTime.dwHighDateTime, data.ftLastWriteTime.dwLowDateTime) },
                    },
                    data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0,
                ));
            }
            if FindNextFileW(handle, &raw mut data).is_err() {
                break;
            }
        }
        let _ = FindClose(handle);
    }
    Ok(found)
}

/// The spelling that allows long paths and takes every letter as it is.
pub fn long(path: &str) -> String {
    if path.starts_with(r"\\") { path.to_owned() } else { format!(r"\\?\{path}") }
}

/// Bytes that are left for us on the disk of a folder.
pub fn free_space(folder: &Path) -> Option<u64> {
    let mut free = 0;
    // SAFETY: the number outlives the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder.as_os_str()), Some(&raw mut free), None, None) }.ok()?;
    Some(free)
}

/// A disk that stays in this PC, such as "D:\\".
pub fn is_fixed(disk: &str) -> bool {
    const FIXED: u32 = 3;
    // SAFETY: only reads the text.
    unsafe { GetDriveTypeW(&HSTRING::from(disk)) == FIXED }
}

/// True also when it exists but may not be looked at. "Gone" must be certain.
pub fn exists(path: &str) -> bool {
    !matches!(fs::symlink_metadata(long(path)), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

/// What is directly inside a folder, and whether each entry is a link.
pub fn look(path: &str) -> io::Result<Vec<(FileEntry, bool)>> {
    list(path).map_err(|error| io::Error::from_raw_os_error(error.code().0 & 0xFFFF))
}

/// True if the path or any folder above it leads somewhere else.
pub fn has_link(path: &str) -> bool {
    path.match_indices('\\').map(|(end, _)| &path[..end]).skip(1).chain([path])
        .any(|part| fs::symlink_metadata(long(part)).is_ok_and(|details| details.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0))
}

/// Moves a file on the same drive. Never replaces another one and never falls back to copying.
pub fn move_file(from: &str, to: &str) -> io::Result<()> {
    // SAFETY: both names outlive the call.
    unsafe { MoveFileExW(&HSTRING::from(long(from)), &HSTRING::from(long(to)), MOVEFILE_WRITE_THROUGH) }.map_err(|error| io::Error::from_raw_os_error(error.code().0 & 0xFFFF))
}

/// The person's Downloads folder, even if it was moved to another drive.
pub fn downloads() -> Option<PathBuf> {
    // SAFETY: Windows allocates the string and we free it right after copying it out.
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Downloads, KNOWN_FOLDER_FLAG(0), None).ok().and_then(|raw| {
            let text = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0.cast()));
            text.filter(|path| !path.is_empty()).map(PathBuf::from)
        })
    };
    known.or_else(|| env::var_os("USERPROFILE").map(|home| PathBuf::from(home).join("Downloads")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_folder_is_found() {
        let folder = downloads().unwrap();
        assert!(folder.is_absolute(), "{folder:?}");
    }
}
