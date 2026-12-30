//! Path helpers that work for both Windows (`\`) and macOS/Unix (`/`) paths.

pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.eq_ignore_ascii_case(b) || a.to_lowercase() == b.to_lowercase()
}

pub fn parent(path: &str) -> Option<&str> {
    path.rsplit_once(['\\', '/']).map(|(parent, _)| parent)
}

pub fn name(path: &str) -> &str {
    path.rsplit_once(['\\', '/']).map_or(path, |(_, name)| name)
}

/// True for the path itself and for everything below it. "C:\Appdata2" is not below "C:\Appdata".
pub fn is_within(path: &str, folder: &str) -> bool {
    let folder = folder.trim_end_matches(['\\', '/']);
    if folder.is_empty() {
        return false;
    }
    let mut parts = path.split(['\\', '/']);
    folder.split(['\\', '/']).all(|expected| parts.next().is_some_and(|part| same(part, expected)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_windows_and_unix_paths() {
        assert_eq!(name(r"C:\Apps\tool.exe"), "tool.exe");
        assert_eq!(name("/Applications/Safari.app"), "Safari.app");
        assert_eq!(parent("/Users/a/script.sh"), Some("/Users/a"));
        assert_eq!(parent(r"C:\Users\a\script.ps1"), Some(r"C:\Users\a"));
        assert!(is_within("/Applications/Foo.app/Contents/MacOS/Foo", "/Applications/Foo.app"));
        assert!(!is_within("/Applications/Foo2.app", "/Applications/Foo.app"));
        assert!(!is_within("/Applications/Foo.app", ""));
        assert!(is_within(r"C:\Windows\System32\cmd.exe", r"C:\Windows"));
        assert!(!is_within(r"C:\Windows2\cmd.exe", r"C:\Windows"));
    }
}
