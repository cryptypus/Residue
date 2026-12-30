//! Filesystem discovery and helpers for macOS/Unix.

use std::{
    env,
    ffi::CString,
    fs,
    io,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::UNIX_EPOCH,
};

use residue_core::snapshot::{FileEntry, Folder};

use crate::PROGRESS;

#[derive(Debug, Clone)]
pub struct Root {
    pub path: String,
    /// How many levels below the root are read.
    pub depth: usize,
}

const EVERYTHING: usize = usize::MAX;

/// Where macOS installers and apps typically place files.
pub fn usual_roots() -> Vec<Root> {
    let mut roots = vec![
        Root { path: "/Applications".into(), depth: 2 },
        Root { path: "/Library/Application Support".into(), depth: 3 },
        Root { path: "/Library/LaunchAgents".into(), depth: 1 },
        Root { path: "/Library/LaunchDaemons".into(), depth: 1 },
    ];
    if let Ok(home) = env::var("HOME") {
        roots.push(Root { path: format!("{home}/Applications"), depth: 2 });
        roots.push(Root { path: format!("{home}/Library/Application Support"), depth: 3 });
        roots.push(Root { path: format!("{home}/Library/LaunchAgents"), depth: 1 });
    }
    roots
}

pub fn roots_of_a_machine() -> Vec<Root> {
    usual_roots()
}

pub fn read(roots: &[Root]) -> (Vec<Folder>, Vec<String>) {
    let mut folders = Vec::new();
    let mut unreadable = Vec::new();
    for root in roots {
        let path = Path::new(&root.path);
        if !path.is_dir() {
            continue;
        }
        visit(path, root.depth, &mut folders, &mut unreadable);
    }
    (folders, unreadable)
}

fn visit(dir: &Path, depth_left: usize, folders: &mut Vec<Folder>, unreadable: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => {
            unreadable.push(dir.to_string_lossy().into_owned());
            return;
        }
    };
    let mut files = Vec::new();
    let mut subdirs = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let Ok(meta) = entry.metadata() else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        PROGRESS.fetch_add(1, Ordering::Relaxed);
        let is_folder = meta.is_dir();
        if is_folder {
            if !meta.file_type().is_symlink() && depth_left > 0 {
                subdirs.push(entry.path());
            }
        }
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        files.push(FileEntry { name, is_folder, size: if is_folder { 0 } else { meta.len() }, modified });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    folders.push(Folder { path: dir.to_string_lossy().into_owned(), entries: files });
    if depth_left > 0 {
        let next_depth = if depth_left == EVERYTHING { EVERYTHING } else { depth_left - 1 };
        for sub in subdirs {
            visit(&sub, next_depth, folders, unreadable);
        }
    }
}

pub fn long(path: &str) -> String {
    path.to_owned()
}

pub fn free_space(folder: &Path) -> Option<u64> {
    let cpath = CString::new(folder.as_os_str().as_bytes()).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(cpath.as_ptr(), &raw mut stat) } != 0 {
        return None;
    }
    Some(u64::from(stat.f_bavail) * stat.f_frsize)
}

pub fn is_fixed(_disk: &str) -> bool {
    true
}

pub fn exists(path: &str) -> bool {
    Path::new(path).exists()
}

pub fn look(path: &str) -> io::Result<Vec<(FileEntry, bool)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let is_folder = meta.is_dir();
        found.push((FileEntry { name, is_folder, size: if is_folder { 0 } else { meta.len() }, modified }, is_folder));
    }
    Ok(found)
}

pub fn has_link(path: &str) -> bool {
    fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

pub fn move_file(from: &str, to: &str) -> io::Result<()> {
    fs::rename(from, to)
}

pub fn downloads() -> Option<PathBuf> {
    env::var_os("HOME").map(|h| PathBuf::from(h).join("Downloads")).filter(|p| p.is_dir())
}
