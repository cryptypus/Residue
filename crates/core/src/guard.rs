//! The last word before anything is removed. Every removal asks here, whatever the window shows.

use crate::{
    compare::{Change, Kind, What},
    path,
};

/// Test entries start with this. A test build can remove nothing else.
pub const TEST_NAME: &str = "RSTest_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    /// A service with this name. Windows has to be asked to remove it, and whoever asks must check first that it is not a driver.
    Service(String),
    /// A task with this path, such as `\Fern\Update`. The same goes for it.
    Task(String),
    Refused(&'static str),
}

/// What is never removed, even if a recording says that it is new.
const NEVER: [&str; 6] = [
    r"\Microsoft\Windows\", r"\Microsoft\Windows NT\", r"\WindowsApps\", r"\Common Files\Microsoft Shared\", r"\Package Cache\", r"\Classes\Local Settings\",
];

/// Exceptions inside those: places where programs register themselves.
const EXCEPT: [&str; 4] = [r"\CurrentVersion\Uninstall\", r"\CurrentVersion\App Paths\", r"\CurrentVersion\Run\", r"\Start Menu\Programs\"];

const SERVICES: &str = r"HKLM\SYSTEM\CurrentControlSet\Services";
const TASKS: &str = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree";

/// Folders that belong to a person, not to a program.
const PERSONAL: [&str; 15] = [
    "Documents", "Downloads", "Desktop", "Pictures", "Music", "Videos", "Saved Games", "Contacts", "Favorites", "Links", "Searches", "3D Objects", "AppData", "OneDrive", "Dropbox",
];

/// What is left of a place below another one.
fn below<'a>(place: &'a str, above: &str) -> Option<&'a str> {
    path::is_within(place, above).then(|| place.get(above.len() + 1..)).flatten()
}

/// `C:\Users`, `C:\Users\Sam` and `C:\Users\Sam\Documents`, but not what is in there.
fn is_personal(place: &str) -> bool {
    let parts: Vec<&str> = place.split('\\').collect();
    parts.get(1).is_some_and(|part| path::same(part, "Users"))
        && (parts.len() <= 3 || (parts.len() == 4 && PERSONAL.iter().any(|name| path::same(parts[3], name) || parts[3].to_lowercase().starts_with(&format!("{} - ", name.to_lowercase())))))
}

/// One folder of the PATH, which is a part of a value and not a value of its own. The value itself is never removed.
pub fn judge_entry(change: &Change, entry: &str, windows: &str, only_tests: bool) -> Verdict {
    let is_path = change.kind == Kind::Value && change.value.as_deref().is_some_and(|value| path::same(value, "Path"));
    let is_known = path::same(&change.path, r"HKCU\Environment") || path::same(&change.path, r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment");
    let is_test = change.path.starts_with(r"HKCU\Software\RSTest_") && path::name(&change.path) == "Environment";
    if only_tests && !is_test {
        return Verdict::Refused("Test build: only RSTest_ items can be removed");
    }
    if !is_path || !(is_known || is_test) || entry.trim().is_empty() || entry.contains(';') {
        return Verdict::Refused("Unusual path");
    }
    if path::is_within(entry, windows) || entry.trim_start().starts_with('%') {
        return Verdict::Refused("Part of Windows");
    }
    Verdict::Allowed
}

fn has(place: &str, part: &str) -> bool {
    place.to_lowercase().contains(&part.to_lowercase())
}

/// `windows` is the Windows folder, `is_shelf` says whether many programs share a place.
pub fn judge(change: &Change, windows: &str, is_shelf: impl Fn(&str) -> bool, only_tests: bool) -> Verdict {
    let place = match &change.value {
        Some(value) => format!("{}\\{value}\\", change.path),
        None => format!("{}\\", change.path),
    };
    if only_tests && !place.split('\\').any(|part| part.starts_with(TEST_NAME)) {
        return Verdict::Refused("Test build: only RSTest_ items can be removed");
    }
    if change.what != What::Added {
        return Verdict::Refused("It was there before");
    }
    // Windows reads "C:\Apps\", "C:\Apps." and "C:\Apps " as "C:\Apps". Only the plain spelling is accepted, so no check can be passed by another one.
    if change.path.split('\\').any(|part| part.is_empty() || part.ends_with(['.', ' '])) || change.path.contains(['/', '*', '?', '"', '<', '>', '|']) {
        return Verdict::Refused("Unusual path");
    }
    match change.kind {
        Kind::File | Kind::Folder => {
            let mut letters = change.path.chars();
            let is_local = letters.next().is_some_and(|letter| letter.is_ascii_alphabetic()) && letters.next() == Some(':') && letters.next() == Some('\\');
            if !is_local {
                return Verdict::Refused("Not on this PC");
            }
            if path::is_within(&change.path, windows) {
                return Verdict::Refused("Part of Windows");
            }
            if is_personal(&change.path) {
                return Verdict::Refused("Holds your own files");
            }
        }
        Kind::Key | Kind::Value => {
            if change.kind == Kind::Key {
                if let Some(name) = below(&change.path, SERVICES).filter(|name| !name.contains('\\')) {
                    return Verdict::Service(name.to_owned());
                }
                if let Some(task) = below(&change.path, TASKS) {
                    return if path::is_within(task, "Microsoft") { Verdict::Refused("Part of Windows") } else { Verdict::Task(format!("\\{task}")) };
                }
            }
            if has(&place, r"\FirewallPolicy\") {
                return Verdict::Refused("Firewall rules are only shown");
            }
            if has(&place, r"\CurrentControlSet\Services\") || has(&place, r"\Schedule\TaskCache\") {
                return Verdict::Refused("Part of a service or task");
            }
            if change.kind == Kind::Value && path::same(path::name(&change.path), "Environment") && change.value.as_deref().is_some_and(|value| path::same(value, "Path")) {
                return Verdict::Refused("Shared by all programs");
            }
            if has(&place, r"\Session Manager\") {
                return Verdict::Refused("Part of Windows");
            }
        }
    }
    let is_common = change.kind == Kind::Folder && path::same(path::name(&change.path), "Common Files");
    if is_common || change.kind != Kind::Value && is_shelf(&change.path) {
        return Verdict::Refused("Shared by all programs");
    }
    if NEVER.iter().any(|part| has(&place, part)) && !EXCEPT.iter().any(|part| has(&place, part)) {
        return Verdict::Refused("Part of Windows");
    }
    Verdict::Allowed
}
