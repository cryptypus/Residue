//! Installed apps, uninstalling and the menu entry. The only uninstaller that is ever started here is the one of this project's sample.

use std::{env, fs, path::{Path, PathBuf}, thread, time::Duration};

use residue_core::{compare::{Change, Kind, What}, owner::Owner};
use residue_engine::{Setup, apps::{self, Uninstaller}, menu, places::{self, Certainty}, recording::{Found, Recordings}, removal::{Removals, State}};
use residue_platform::{files, processes, registry, tasks::{self, Task}};

const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\RSTest_Fernling";

fn setup(root: &Path) -> Setup {
    Setup {
        data: root.join("data"),
        windows: env::var("SystemRoot").unwrap(),
        folders: vec![files::Root { path: root.join("Apps").to_string_lossy().into_owned(), depth: usize::MAX }],
        keys: vec![],
        only_tests: true,
    }
}

#[test]
fn commands_are_split_like_windows_does() {
    let split = |command: &str| apps::split_command(command).unwrap();
    assert_eq!(split(r#""C:\Program Files\Fern\un.exe" /S --x"#), (r"C:\Program Files\Fern\un.exe".into(), "/S --x".into()));
    assert_eq!(split(r"C:\Program Files\Fern\un.exe /S"), (r"C:\Program Files\Fern\un.exe".into(), "/S".into()));
    assert_eq!(split("MsiExec.exe /X{1}"), ("MsiExec.exe".into(), "/X{1}".into()));
    assert_eq!(split("rundll32 a.dll,b"), ("rundll32".into(), "a.dll,b".into()));
    assert_eq!(apps::split_command(r#""broken"#), None);
}

/// Decides only. Nothing in this test could start a program, whatever the answer is.
#[test]
fn a_test_build_says_no_to_every_other_uninstaller() {
    for command in [r#""C:\Program Files\Fern\un.exe" /S"#, "MsiExec.exe /X{1}", r#""C:\Program Files\Fern\un.exe" C:\RSTest_Fern"#, r"C:\My RSTest_App\un.exe", ""] {
        assert!(apps::uninstaller(command, true).is_err(), "{command}");
    }
    assert!(apps::uninstaller(r#""C:\RSTest_Fern\un.exe" /S"#, true).is_ok());
    assert_eq!(apps::uninstaller("MsiExec.exe /I{1}", false).unwrap().1, "/X{1}");
}

#[test]
fn a_pretend_app_is_found_uninstalled_and_its_leftovers_go() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Fernling");
    let _ = fs::remove_dir_all(&root);
    let home = root.join("Apps").join("RSTest_Fernling");
    // Found by its name only, because it is not where the program says it is.
    let other = root.join("Apps").join("rstest-fernling");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("cache.txt"), "cache").unwrap();
    let sample = env::current_exe().unwrap().ancestors().map(|folder| folder.join("RSTest_Sample.exe")).find(|file| file.exists());
    fs::copy(sample.expect("build the workspace first"), home.join("RSTest_Sample.exe")).unwrap();
    fs::write(home.join("RSTest_Fernling.exe"), "only a name").unwrap();
    fs::write(home.join("app.txt"), "program").unwrap();
    fs::write(home.join("settings.txt"), "left behind").unwrap();
    let folder = home.to_string_lossy().into_owned();
    let put = |name: &str, text: &str| registry::put(KEY, name, &registry::text_data(text)).unwrap();
    put("DisplayName", "RSTest_Fernling 4.2");
    put("InstallLocation", &folder);
    put("UninstallString", &format!(r#""{folder}\RSTest_Sample.exe" uninstall "{folder}" "{KEY}""#));

    let setup = setup(&root);
    let app = apps::installed(&setup).into_iter().find(|app| app.id == KEY).unwrap();
    assert_eq!(app.folder.as_deref(), Some(folder.as_str()));
    assert_eq!(app.icon, Some(format!(r"{folder}\RSTest_Fernling.exe")), "it registers no icon");
    let places = places::locations(&setup, &app).unwrap();
    let of = |path: &str| places.iter().find(|place| place.path == path).map(|place| (place.certainty, place.files));
    assert_eq!(of(&folder), Some((Certainty::Named, 4)));
    assert_eq!(of(KEY).map(|(certainty, _)| certainty), Some(Certainty::Named));
    assert_eq!(of(&other.to_string_lossy()), Some((Certainty::ByName, 1)));

    let recording = apps::uninstall(&setup, KEY).unwrap();
    let uninstaller = home.join("RSTest_Sample.exe").to_string_lossy().into_owned();
    let until = |is_so: &dyn Fn() -> bool| (0..200).any(|_| is_so() || { thread::sleep(Duration::from_millis(100)); false });
    assert!(until(&|| registry::look(KEY).unwrap().is_none()), "the uninstaller did not finish");
    // While it runs, nothing may be removed. On a busy PC it takes a while to end after its last step.
    assert!(until(&|| !processes::all().unwrap().iter().any(|process| process.path.as_ref().is_some_and(|path| path.eq_ignore_ascii_case(&uninstaller)))), "the uninstaller is still there");
    let items = Recordings::new(&setup).look(&recording.id).unwrap();
    let left: Vec<_> = items.iter().filter(|item| item.is_still_there).collect();
    assert!(left.iter().any(|item| item.found.change.path == folder && item.found.owner == Owner::Program));
    assert!(left.iter().any(|item| item.found.change.path == other.to_string_lossy() && item.found.owner == Owner::Unsure), "a name that fits is only a hint");
    assert!(!left.iter().any(|item| item.found.change.kind == Kind::Key));
    let mine: Vec<usize> = left.iter().filter(|item| item.found.owner == Owner::Program).map(|item| item.index).collect();
    let removal = Removals::new(&setup).remove(&recording.id, &mine).unwrap();
    assert_eq!(removal.problems, []);
    assert!(!home.exists() && other.exists());
    Removals::new(&setup).restore(&removal.id).unwrap();
    assert_eq!(fs::read_to_string(home.join("settings.txt")).unwrap(), "left behind");
    fs::remove_dir_all(&root).unwrap();
}

fn clear(path: &str) {
    assert!(path.contains("RSTest_"));
    if let Ok(Some((values, children))) = registry::look(path) {
        children.iter().for_each(|child| clear(&format!("{path}\\{child}")));
        values.iter().for_each(|value| registry::remove_value(path, &value.name).unwrap());
        registry::remove_empty_key(path).unwrap();
    }
}

/// Removes what the test has made, also if it fails half-way.
struct Tidy(Vec<String>, String, PathBuf);

impl Drop for Tidy {
    fn drop(&mut self) {
        self.0.iter().for_each(|key| clear(key));
        let _ = tasks::remove(&self.1);
        let _ = fs::remove_dir_all(&self.2);
    }
}

/// The smallest shortcut that Windows would still open.
fn shortcut(target: &str) -> Vec<u8> {
    let mut bytes = vec![0; 0x4c];
    bytes[0] = 0x4c;
    bytes[4..20].copy_from_slice(&[1, 0x14, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
    bytes[0x14] = 2;
    for number in [28 + target.len() + 1, 28, 1, 0, 28, 0, 0] {
        bytes.extend((number as u32).to_le_bytes());
    }
    bytes.extend(target.as_bytes());
    bytes.push(0);
    bytes
}

#[test]
fn an_app_without_an_uninstaller_is_removed_by_hand_and_comes_back() {
    let name = "RSTest_Byhand";
    let uninstall = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall";
    let (key, inner) = (format!(r"{uninstall}\{name}"), format!(r"{uninstall}\RSTest_Inner"));
    let classes = r"HKCU\Software\Classes";
    let (kind, click, own) = (format!(r"{classes}\{name}.file"), format!(r"{classes}\Directory\shell\{name}"), format!(r"HKCU\Software\{name}"));
    let task = format!(r"\{name}");
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let tidy = Tidy(vec![key.clone(), inner.clone(), kind.clone(), click.clone(), own.clone()], task.clone(), root.clone());
    let _ = fs::remove_dir_all(&root);
    let apps_folder = root.join("Apps");
    let home = apps_folder.join(name);
    let menu = apps_folder.join(r"Microsoft\Windows\Start Menu\Programs").join("RSTest_Menu");
    fs::create_dir_all(home.join("bin")).unwrap();
    fs::create_dir_all(&menu).unwrap();
    fs::write(home.join("bin").join("part.txt"), "library").unwrap();
    let folder = home.to_string_lossy().into_owned();
    let program = format!(r"{folder}\RSTest_App.exe");
    fs::write(&program, "only a name").unwrap();
    fs::write(menu.join("Start.lnk"), shortcut(&program)).unwrap();
    let text = |key: &str, name: &str, text: &str| registry::put(key, name, &registry::text_data(text)).unwrap();
    text(&key, "DisplayName", name);
    text(&key, "InstallLocation", &folder);
    text(&key, "UninstallString", &format!(r#""{folder}\gone.exe""#));
    text(&format!(r"{kind}\shell\open\command"), "", &format!(r#""{program}" "%1""#));
    text(&format!(r"{click}\command"), "", &format!(r#""{program}" "%V""#));
    text(&own, "Setting", "a hint only");
    let definition = format!(r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals><Actions Context="Author"><Exec><Command>{program}</Command></Exec></Actions></Task>"#);
    let _ = tasks::remove(&task);
    tasks::create(&Task { path: task.clone(), definition, rights: String::new() }).unwrap();
    let created = tasks::get(&task).unwrap();

    let setup = setup(&root);
    let app = apps::installed(&setup).into_iter().find(|app| app.id == key).unwrap();
    assert_eq!(app.uninstaller, Uninstaller::Missing);
    assert!(apps::uninstall(&setup, &key).is_err());
    let places = places::locations(&setup, &app).unwrap();
    let certainty = |path: &str| places.iter().find(|place| place.path.eq_ignore_ascii_case(path)).map(|place| (place.certainty, place.role));
    let tree = format!(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree\{name}");
    assert_eq!(certainty(&folder), Some((Certainty::Named, None)));
    assert_eq!(certainty(&menu.to_string_lossy()), Some((Certainty::Named, Some("Shortcut"))), "a menu folder with nothing else in it goes too");
    assert_eq!(certainty(&kind), Some((Certainty::Named, Some("File type"))));
    assert_eq!(certainty(&click), Some((Certainty::Named, Some("Right-click menu"))));
    assert_eq!(certainty(&tree), Some((Certainty::Named, Some("Task"))));
    assert_eq!(certainty(&own), Some((Certainty::ByName, None)));

    let recording = apps::by_hand(&setup, &key).unwrap();
    assert!(recording.is_by_hand && home.exists(), "listing removes nothing");
    let recordings = Recordings::new(&setup);
    let sure: Vec<usize> = recordings.look(&recording.id).unwrap().iter().filter(|item| item.found.owner == Owner::Program).map(|item| item.index).collect();
    assert_eq!(sure.len(), 6);
    let removals = Removals::new(&setup);
    let removal = removals.remove(&recording.id, &sure).unwrap();
    assert_eq!(removal.problems, []);
    assert!(!home.exists() && !menu.exists() && tasks::get(&task).is_err());
    assert!([&key, &kind, &click].iter().all(|key| registry::look(key).unwrap().is_none()));
    assert!(registry::look(&own).unwrap().is_some(), "nobody picked the hint");
    assert!(recordings.look(&recording.id).unwrap().iter().all(|item| item.is_still_there == (item.found.owner != Owner::Program)));

    let back = removals.restore(&removal.id).unwrap();
    assert_eq!((back.state, back.problems), (State::Restored, vec![]));
    assert_eq!(fs::read_to_string(home.join("bin").join("part.txt")).unwrap(), "library");
    assert_eq!(fs::read(menu.join("Start.lnk")).unwrap(), shortcut(&program));
    assert_eq!(tasks::get(&task).unwrap().definition, created.definition);
    assert_eq!(registry::text(&format!(r"{kind}\shell\open\command"), ""), Some(format!(r#""{program}" "%1""#)));

    // Another app moves in. From now on nobody can be sure, and what points to the other app is not listed at all.
    text(&inner, "DisplayName", "RSTest_Inner");
    text(&inner, "InstallLocation", &format!(r"{folder}\bin"));
    text(&format!(r"{click}\command"), "", &format!(r"{folder}\bin\other.exe"));
    let places = places::locations(&setup, &app).unwrap();
    assert_eq!(places.iter().find(|place| place.path == folder).map(|place| place.certainty), Some(Certainty::Shared));
    assert!(!places.iter().any(|place| place.path == click));
    drop(tidy);
    assert!(tasks::get(&task).is_err() && !root.exists());
}

#[test]
fn folders_leave_a_path_and_come_back() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Path");
    let key = r"HKCU\Software\RSTest_Path\Environment";
    let tidy = Tidy(vec![r"HKCU\Software\RSTest_Path".into()], r"\RSTest_None".into(), root.clone());
    let setup = setup(&root);
    let was = registry::Data { kind: 2, ..registry::text_data(r"%SystemRoot%\x;C:\Fern\bin;;C:\Other;c:\fern\tools ") };
    registry::put(key, "Path", &was).unwrap();
    let found = |entry: &str| Found {
        change: Change { kind: Kind::Value, what: What::Added, path: key.into(), value: Some("Path".into()), contents: 0, bytes: 0 },
        owner: Owner::Program, before: None, role: None, certainty: None, entry: Some(entry.into()),
    };
    let recording = Recordings::new(&setup).from_places("Path", &[found(r"C:\Fern\bin"), found(r"C:\Fern\tools"), found(r"C:\Not there"), Found { entry: None, ..found("") }], true).unwrap();
    let there = || Recordings::new(&setup).look(&recording.id).unwrap().iter().map(|item| item.is_still_there).collect::<Vec<_>>();
    assert_eq!(there(), [true, true, false, true]);
    let removal = Removals::new(&setup).remove(&recording.id, &[0, 1, 2, 3]).unwrap();
    assert_eq!(removal.problems.iter().map(|problem| problem.why.as_str()).collect::<Vec<_>>(), ["Shared by all programs"], "the whole PATH is never removed");
    assert_eq!(registry::get(key, "Path").unwrap().unwrap(), registry::Data { kind: 2, ..registry::text_data(r"%SystemRoot%\x;;C:\Other") });
    assert_eq!(there(), [false, false, false, true]);
    Removals::new(&setup).restore(&removal.id).unwrap();
    assert_eq!(registry::get(key, "Path").unwrap().unwrap(), was);
    drop(tidy);
}

/// Decides only. Reads the services of this PC and changes none.
#[test]
fn drivers_and_services_of_windows_always_stay() {
    let services = r"HKLM\SYSTEM\CurrentControlSet\Services";
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Decide");
    let tidy = Tidy(vec![], r"\RSTest_None".into(), root.clone());
    // As strict as the real one is about what Windows owns, but nothing here is ever removed.
    let setup = Setup { only_tests: false, ..setup(&root) };
    let found = |name: &str| Found { change: Change { kind: Kind::Key, what: What::Added, path: format!("{services}\\{name}"), value: None, contents: 0, bytes: 0 }, owner: Owner::Program, before: None, role: None, certainty: None, entry: None };
    let (_, names) = registry::look(services).unwrap().unwrap();
    let recording = Recordings::new(&setup).from_places("Services", &names.iter().map(|name| found(name)).collect::<Vec<_>>(), true).unwrap();
    let items = Recordings::new(&setup).look(&recording.id).unwrap();
    let mut drivers = 0;
    for (item, name) in items.iter().zip(&names) {
        let key = format!("{services}\\{name}");
        if registry::number(&key, "Type").is_some_and(|kind| kind & 0x0b != 0) {
            drivers += 1;
            assert_eq!(item.refused, Some("Drivers are only shown"), "{name}");
        }
        if registry::text(&key, "ImagePath").is_some_and(|command| command.to_lowercase().contains(r"\windows\system32\")) {
            assert!(item.refused.is_some(), "{name}");
        }
    }
    assert!(drivers > 100);
    drop(tidy);
}

/// The tests of the menu share its entries.
static MENU: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_menu_entry_comes_and_goes() {
    let _turn = MENU.lock().unwrap_or_else(|stuck| stuck.into_inner());
    let setup = setup(&PathBuf::from("RSTest_Menu"));
    menu::set(&setup, menu::Entry::Analyze, true).unwrap();
    menu::set(&setup, menu::Entry::Sandbox, true).unwrap();
    assert!(menu::is_on(&setup, menu::Entry::Analyze) && menu::is_on(&setup, menu::Entry::Sandbox));
    menu::set(&setup, menu::Entry::Sandbox, false).unwrap();
    assert!(!menu::is_on(&setup, menu::Entry::Sandbox) && menu::is_on(&setup, menu::Entry::Analyze), "each by itself");
    let command = registry::text(r"HKCU\Software\Classes\*\shell\RSTest_Residue\command", "").unwrap();
    menu::set(&setup, menu::Entry::Analyze, false).unwrap();
    assert!(command.starts_with('"') && command.ends_with(r#"" --analyze "%1""#), "{command}");
    assert!(!menu::is_on(&setup, menu::Entry::Analyze));
    menu::set(&setup, menu::Entry::Analyze, false).unwrap();
}

#[test]
fn an_entry_that_is_there_already_is_replaced() {
    let _turn = MENU.lock().unwrap_or_else(|stuck| stuck.into_inner());
    const PLACE: &str = r"HKCU\Software\Classes\*\shell";
    let (setup, was, other) = (setup(&PathBuf::from("RSTest_Menu")), format!(r"{PLACE}\RSTest_OldResidue"), format!(r"{PLACE}\RSTest_Fern"));
    let put = |key: &str, command: &str| {
        registry::put(key, "", &registry::text_data("Analyze with Residue")).unwrap();
        registry::put(&format!(r"{key}\command"), "", &registry::text_data(command)).unwrap();
    };
    let is_there = |key: &str| registry::look(key).unwrap().is_some();
    put(&was, r#""C:\RSTest_Old\residue-app.exe" --analyze "%1""#);
    put(&other, r#""C:\RSTest_Other\fern.exe" --analyze "%1""#);
    let found = menu::is_on(&setup, menu::Entry::Analyze);
    menu::set(&setup, menu::Entry::Analyze, true).unwrap();
    let (is_replaced, stayed) = (!is_there(&was), is_there(&other));
    let command = registry::text(&format!(r"{PLACE}\RSTest_Residue\command"), "").unwrap();
    put(&was, r#""C:\RSTest_Old\residue-app.exe" --analyze "%1""#);
    menu::set(&setup, menu::Entry::Analyze, false).unwrap();
    let is_gone = !is_there(&was) && !menu::is_on(&setup, menu::Entry::Analyze);
    registry::remove_value(&format!(r"{other}\command"), "").unwrap();
    registry::remove_empty_key(&format!(r"{other}\command")).unwrap();
    registry::remove_value(&other, "").unwrap();
    registry::remove_empty_key(&other).unwrap();
    assert!(found && is_replaced && is_gone, "{found} {is_replaced} {is_gone}");
    assert!(stayed, "entries of other programs are not touched");
    assert!(!command.contains("RSTest_Old"), "{command}");
}
