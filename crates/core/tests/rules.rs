use residue_core::{
    activity::{Activity, FileUse, KeyUse},
    compare::{Change, Kind, What, compare},
    guard::{Verdict, judge, judge_entry},
    owner::{Owner, Shelves, confirm_all, sort_out},
    path,
    snapshot::{FileEntry, Folder, Key, Snapshot, Value},
};

fn folder(path: &str, files: &[(&str, u64)], folders: &[&str]) -> Folder {
    let file = |(name, size): &(&str, u64)| FileEntry { name: (*name).into(), is_folder: false, size: *size, modified: 1 };
    let below = |name: &&str| FileEntry { name: (*name).into(), is_folder: true, size: 0, modified: 0 };
    Folder { path: path.into(), entries: files.iter().map(file).chain(folders.iter().map(below)).collect() }
}

fn key(path: &str, values: &[(&str, u64)]) -> Key {
    Key { path: path.into(), values: values.iter().map(|(name, fingerprint)| Value { name: (*name).into(), kind: 1, fingerprint: *fingerprint, data: None }).collect() }
}

fn snapshot(folders: Vec<Folder>, keys: Vec<Key>) -> Snapshot {
    let mut snapshot = Snapshot { folders, keys, unreadable: vec![] };
    snapshot.sort();
    snapshot
}

fn added(kind: Kind, path: &str, value: Option<&str>) -> Change {
    Change { kind, what: What::Added, path: path.into(), value: value.map(Into::into), contents: 0, bytes: 0 }
}

fn shelves() -> Shelves {
    Shelves::new([r"C:\Program Files", r"C:\ProgramData", r"C:\Users\Sam\AppData\Local", r"C:\Users\Sam\AppData\Roaming"].map(String::from))
}

#[test]
fn a_new_folder_is_one_change_with_everything_in_it() {
    let before = snapshot(vec![folder(r"C:\P", &[("old.txt", 1)], &[])], vec![]);
    let after = snapshot(
        vec![
            folder(r"C:\P", &[("old.txt", 2), ("new.txt", 5)], &["App", "App-2"]),
            folder(r"C:\P\App", &[("a.exe", 10)], &["bin"]),
            folder(r"C:\P\App\bin", &[("b.dll", 20), ("c.dll", 30)], &[]),
            // Sorts between "App" and "App\bin" as plain text, but is a neighbour and not a child.
            folder(r"C:\P\App-2", &[("d", 1)], &[]),
        ],
        vec![],
    );
    let changes = compare(&before, &after);
    let find = |path: &str| changes.iter().find(|change| change.path == path).unwrap();
    assert_eq!(changes.len(), 4);
    assert_eq!((find(r"C:\P\App").contents, find(r"C:\P\App").bytes), (3, 60));
    assert_eq!(find(r"C:\P\App-2").contents, 1);
    assert_eq!(find(r"C:\P\old.txt").what, What::Changed);
    assert_eq!(find(r"C:\P\new.txt").what, What::Added);
    assert!(compare(&after, &after).is_empty());
    assert!(compare(&after, &before).iter().filter(|change| change.kind == Kind::Folder).all(|change| change.what == What::Removed));
}

#[test]
fn registry_values_are_compared_inside_keys_that_stay() {
    let before = snapshot(vec![], vec![key(r"HKCU\Software\Run", &[("a", 1), ("b", 1), ("c", 1)])]);
    let after = snapshot(vec![], vec![key(r"HKCU\Software\Run", &[("a", 1), ("b", 2), ("", 9)]), key(r"HKCU\Software\App", &[("x", 1)]), key(r"HKCU\Software\App\Sub", &[("y", 1), ("z", 1)])]);
    let changes = compare(&before, &after);
    let value = |name: &str| changes.iter().find(|change| change.value.as_deref() == Some(name)).map(|change| change.what);
    assert_eq!((value("a"), value("b"), value("c"), value("")), (None, Some(What::Changed), Some(What::Removed), Some(What::Added)));
    assert_eq!(changes.iter().find(|change| change.kind == Kind::Key).map(|change| (change.path.as_str(), change.contents)), Some((r"HKCU\Software\App", 3)));
}

#[test]
fn a_place_that_could_not_be_read_is_never_called_new_or_gone() {
    let full = snapshot(vec![folder(r"C:\P\Secret", &[("a", 1)], &[])], vec![key(r"HKLM\SOFTWARE\Secret", &[("a", 1)])]);
    let blind = Snapshot { unreadable: vec![r"C:\P\Secret".into(), r"HKLM\SOFTWARE\Secret".into()], ..Snapshot::default() };
    assert!(compare(&blind, &full).is_empty());
    assert!(compare(&full, &blind).is_empty());
}

#[test]
fn new_homes_belong_to_the_program_and_other_apps_keep_theirs() {
    let changes = [
        added(Kind::Folder, r"C:\Program Files\Fern Notes", None),
        added(Kind::Key, r"HKCU\Software\Fern Notes", None),
        added(Kind::Value, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", Some("FernNotes")),
        added(Kind::File, r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Fern Notes.lnk", None),
        // Not a home, but it carries the name of one.
        added(Kind::Key, r"HKLM\SOFTWARE\Classes\Directory\shell\Open with Fern", None),
        added(Kind::File, r"C:\Users\Sam\AppData\Roaming\Code\logs\window.log", None),
        added(Kind::File, r"C:\Users\Sam\AppData\Local\Temp\fern-setup.tmp", None),
        added(Kind::Folder, r"C:\Users\Sam\AppData\Local\Temp\abc", None),
        Change { what: What::Changed, ..added(Kind::File, r"C:\Users\Sam\AppData\Local\Chrome\Fern Notes.db", None) },
    ];
    use Owner::*;
    assert_eq!(sort_out(&changes, &shelves()), [Program, Program, Program, Program, Program, Unsure, Background, Background, Unsure]);
}

/// Seen in a real machine: Windows is never idle.
#[test]
fn what_windows_does_next_to_a_sample_stays_apart() {
    let changed = |kind, path, value| Change { what: What::Changed, ..added(kind, path, value) };
    let changes = [
        // The file did these, also in places that are noisy otherwise.
        added(Kind::Folder, r"C:\Users\User\RSTest_Apps", None),
        added(Kind::File, r"C:\Users\User\AppData\Local\Temp\dropped.exe", None),
        changed(Kind::File, r"C:\ProgramData\Microsoft\Windows Defender\Scans\seen.bin", None),
        Change { what: What::Removed, ..added(Kind::File, r"C:\Users\User\Documents\plan.docx", None) },
        changed(Kind::Value, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced", Some("Hidden")),
        added(Kind::Value, r"HKCU\Software\Classes\ms-settings\shell\open\command", Some("")),
        // Windows did these.
        changed(Kind::File, r"C:\Users\User\ntuser.dat.LOG1", None),
        changed(Kind::File, r"C:\ProgramData\Microsoft\EdgeUpdate\Log\MicrosoftEdgeUpdate.log", None),
        changed(Kind::File, r"C:\ProgramData\Microsoft\Windows\AppRepository\StateRepository-Machine.srd", None),
        changed(Kind::Value, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tasks\{1}", Some("DynamicInfo")),
        // Nobody knows. A new task and a new root certificate are never called noise.
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tasks\{2}", None),
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\SystemCertificates\ROOT\Certificates\AB", None),
    ];
    let file = |path: &str| FileUse { path: path.into(), ..FileUse::default() };
    let activity = Activity {
        files: vec![
            FileUse { is_new: true, ..file(r"c:\users\user\RSTest_Apps") }, FileUse { is_new: true, ..file(r"C:\Users\User\AppData\Local\Temp\dropped.exe") },
            FileUse { written: 5, ..file(r"C:\ProgramData\Microsoft\Windows Defender\Scans\seen.bin") }, FileUse { is_deleted: true, ..file(r"C:\Users\User\Documents\plan.docx") },
            // Reading alone changes nothing.
            FileUse { read: 9, ..file(r"C:\Users\User\ntuser.dat.LOG1") },
        ],
        keys: vec![
            KeyUse { path: r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced".into(), changed: vec!["hidden".into()], ..KeyUse::default() },
            KeyUse { path: r"HKCU\Software\Classes\ms-settings\shell\open\command".into(), changed: vec!["(default)".into()], ..KeyUse::default() },
        ],
        ..Activity::default()
    };
    let mut owners = sort_out(&changes, &shelves());
    confirm_all(&changes, &mut owners, &activity);
    use Owner::*;
    assert_eq!(owners, [Program, Program, Program, Program, Program, Program, Background, Background, Background, Background, Unsure, Unsure]);
}

#[test]
fn only_new_things_of_programs_can_be_removed() {
    let ask = |change: &Change| judge(change, r"C:\Windows", |place| shelves().is_inside(place), false);
    for allowed in [
        added(Kind::Folder, r"C:\Program Files\Fern Notes", None),
        added(Kind::Key, r"HKLM\SOFTWARE\Fern Notes", None),
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Fern", None),
        added(Kind::Value, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", Some("Fern")),
        added(Kind::File, r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Fern.lnk", None),
    ] {
        assert_eq!(ask(&allowed), Verdict::Allowed, "{allowed:?}");
    }
    for refused in [
        added(Kind::File, r"c:\windows\system32\drivers\fern.sys", None),
        added(Kind::Folder, r"C:\Program Files", None),
        added(Kind::Folder, r"C:\Program Files\", None),
        added(Kind::Folder, r"C:\Program Files\WindowsApps\Fern", None),
        added(Kind::Folder, r"C:\Program Files\Fern\..\Common Files", None),
        added(Kind::Folder, r"C:\Program Files.", None),
        added(Kind::Folder, r"C:\Program Files ", None),
        added(Kind::Folder, r"C:\\Program Files", None),
        added(Kind::Folder, r"C:/Program Files", None),
        added(Kind::Folder, r"\\server\share\Fern", None),
        added(Kind::Folder, r"C:", None),
        added(Kind::Key, r"HKCU\Software", None),
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon", None),
        added(Kind::Value, r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System", Some("EnableLUA")),
        added(Kind::Key, r"HKLM\SYSTEM\CurrentControlSet\Services", None),
        added(Kind::Key, r"HKLM\SYSTEM\CurrentControlSet\Services\Fern\Parameters", None),
        added(Kind::Value, r"HKLM\SYSTEM\CurrentControlSet\Services\Fern", Some("ImagePath")),
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree", None),
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree\Microsoft\Windows\Defrag", None),
        added(Kind::Key, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tasks\{1}", None),
        added(Kind::Value, r"HKLM\SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules", Some("{1}")),
        added(Kind::Value, r"HKCU\Environment", Some("PATH")),
        added(Kind::Folder, r"C:\Users", None),
        added(Kind::Folder, r"C:\Users\Sam", None),
        added(Kind::Folder, r"C:\Users\Sam\documents", None),
        added(Kind::Folder, r"C:\Users\Sam\OneDrive - Fern", None),
        added(Kind::Folder, r"C:\Users\Sam\AppData", None),
        added(Kind::Folder, r"C:\Program Files\Common Files", None),
        added(Kind::Value, r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment", Some("Path")),
        Change { what: What::Changed, ..added(Kind::File, r"C:\Program Files\Fern\a.txt", None) },
        Change { what: What::Removed, ..added(Kind::Folder, r"C:\Program Files\Fern", None) },
    ] {
        assert!(matches!(ask(&refused), Verdict::Refused(_)), "{refused:?}");
    }
}

#[test]
fn services_and_tasks_have_a_way_of_their_own() {
    let ask = |path: &str, only_tests| judge(&added(Kind::Key, path, None), r"C:\Windows", |place| shelves().is_inside(place), only_tests);
    let task = |path: &str| format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree{path}");
    assert_eq!(ask(r"HKLM\SYSTEM\CurrentControlSet\Services\Fern", false), Verdict::Service("Fern".into()));
    assert_eq!(ask(&task(r"\Fern\Update"), false), Verdict::Task(r"\Fern\Update".into()));
    assert!(matches!(ask(r"HKLM\SYSTEM\CurrentControlSet\Services\Fern", true), Verdict::Refused(_)));
    assert!(matches!(ask(&task(r"\Fern"), true), Verdict::Refused(_)));
    assert_eq!(ask(r"HKLM\SYSTEM\CurrentControlSet\Services\RSTest_Fern", true), Verdict::Service("RSTest_Fern".into()));
}

#[test]
fn only_one_folder_of_the_path_can_go() {
    let ask = |key: &str, value: &str, entry: &str, only_tests| judge_entry(&added(Kind::Value, key, Some(value)), entry, r"C:\Windows", only_tests) == Verdict::Allowed;
    assert!(ask(r"HKCU\Environment", "Path", r"C:\Fern\bin", false));
    assert!(ask(r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "PATH", r"C:\Fern\bin", false));
    assert!(ask(r"HKCU\Software\RSTest_1\Environment", "Path", r"C:\Fern\bin", true));
    for (key, value, entry, only_tests) in [
        (r"HKCU\Environment", "Path", r"C:\Fern\bin", true), (r"HKCU\Environment", "TEMP", r"C:\Fern", false), (r"HKCU\Software\Fern", "Path", r"C:\Fern", false),
        (r"HKCU\Environment", "Path", r"C:\Windows\system32", false), (r"HKCU\Environment", "Path", r"%SystemRoot%\x", false), (r"HKCU\Environment", "Path", "", false), (r"HKCU\Environment", "Path", r"C:\a;C:\b", false),
    ] {
        assert!(!ask(key, value, entry, only_tests), "{key} {value} {entry}");
    }
}

#[test]
fn a_test_build_removes_only_test_items() {
    let ask = |path: &str| judge(&added(Kind::Folder, path, None), r"C:\Windows", |place| shelves().is_inside(place), true);
    assert_eq!(ask(r"C:\ProgramData\RSTest_App"), Verdict::Allowed);
    assert_eq!(ask(r"C:\ProgramData\RSTest_App\below"), Verdict::Allowed);
    for other in [r"C:\ProgramData\Fern", r"C:\ProgramData\My RSTest_App", r"C:\ProgramData\rstest_app", r"C:\Windows\RSTest_App"] {
        assert!(matches!(ask(other), Verdict::Refused(_)), "{other}");
    }
}

#[test]
fn neighbours_are_not_inside() {
    assert!(path::is_within(r"C:\APP\x", r"c:\App"));
    assert!(path::is_within(r"C:\App", r"C:\App\"));
    assert!(!path::is_within(r"C:\App2", r"C:\App"));
    assert!(!path::is_within(r"C:\", r"C:\App"));
}
