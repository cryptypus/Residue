//! Windows compares names without looking at upper and lower case, so everything here does too.

pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

pub fn parent(path: &str) -> Option<&str> {
    path.rsplit_once('\\').map(|(parent, _)| parent)
}

pub fn name(path: &str) -> &str {
    path.rsplit_once('\\').map_or(path, |(_, name)| name)
}

/// True for the path itself and for everything below it. "C:\Appdata2" is not below "C:\Appdata".
pub fn is_within(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches('\\');
    let mut parts = path.split('\\');
    folder.split('\\').all(|expected| parts.next().is_some_and(|part| same(part, expected)))
}
