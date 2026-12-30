//! The whole way on a small place of its own: record, "install", look, remove, undo. Everything is named RSTest_.

use std::{env, fs, path::PathBuf, process, sync::atomic::{AtomicU32, Ordering}};

use residue_core::owner::Owner;
use residue_engine::{Setup, recording::{Recordings, Stage}, removal::{Removals, State}};
use residue_platform::{files, registry};

static NUMBER: AtomicU32 = AtomicU32::new(0);

struct Place {
    root: PathBuf,
    apps: String,
    key: String,
    setup: Setup,
}

impl Place {
    fn new() -> Self {
        let name = format!("RSTest_{}_{}", process::id(), NUMBER.fetch_add(1, Ordering::Relaxed));
        // Not in the temp folder: changes there count as background.
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(&name);
        let apps = root.join("Apps").to_string_lossy().into_owned();
        fs::create_dir_all(&apps).unwrap();
        fs::create_dir_all(root.join("Apps").join("Other")).unwrap();
        fs::write(root.join("Apps").join("Other").join("own.txt"), "x").unwrap();
        let key = format!(r"HKCU\Software\{name}");
        registry::put(&key, "old", &registry::Data { kind: 1, bytes: vec![65, 0, 0, 0] }).unwrap();
        let setup = Setup {
            data: root.join("data"),
            windows: env::var("SystemRoot").unwrap(),
            folders: vec![files::Root { path: apps.clone(), depth: usize::MAX }],
            keys: vec![registry::Root { path: key.clone() }],
            only_tests: true,
        };
        Self { root, apps, key, setup }
    }

    fn install(&self) {
        fs::create_dir_all(format!(r"{}\RSTest_App\bin", self.apps)).unwrap();
        fs::write(format!(r"{}\RSTest_App\app.exe", self.apps), "program").unwrap();
        fs::write(format!(r"{}\RSTest_App\bin\part.dll", self.apps), "library").unwrap();
        fs::write(format!(r"{}\Other\own.txt", self.apps), "another app wrote this").unwrap();
        registry::put(&self.key, "old", &registry::Data { kind: 1, bytes: vec![66, 0, 0, 0] }).unwrap();
        registry::put(&format!(r"{}\RSTest_App\Sub", self.key), "", &registry::Data { kind: 3, bytes: vec![1, 2, 3] }).unwrap();
        // Text without an end. Many programs write it, and only an exact copy brings it back.
        registry::put(&format!(r"{}\RSTest_App", self.key), "odd", &registry::Data { kind: 1, bytes: vec![65, 0, 66] }).unwrap();
    }

    fn state(&self) -> (Vec<(String, String)>, Vec<(String, String, registry::Data)>) {
        let snapshot = residue_platform::record(&self.setup.folders, &self.setup.keys, false);
        let files = snapshot.folders.iter().flat_map(|folder| folder.entries.iter().map(move |entry| {
            let path = format!("{}\\{}", folder.path, entry.name);
            (path.clone(), if entry.is_folder { String::new() } else { format!("{} {}", fs::read_to_string(path).unwrap(), entry.modified) })
        }));
        let values = snapshot.keys.iter().flat_map(|key| key.values.iter().map(move |value| (key.path.clone(), value.name.clone(), registry::get(&key.path, &value.name).unwrap().unwrap())));
        (files.collect(), values.collect())
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        fn clear(path: &str) {
            if let Ok(Some((values, children))) = registry::look(path) {
                children.iter().for_each(|child| clear(&format!("{path}\\{child}")));
                values.iter().for_each(|value| registry::remove_value(path, &value.name).unwrap());
                registry::remove_empty_key(path).unwrap();
            }
        }
        assert!(self.key.contains("RSTest_"));
        clear(&self.key);
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A second drive that is really a folder of this test.
struct Drive(String);

impl Drive {
    fn new(folder: &std::path::Path) -> Self {
        let letter = ('G'..='Z').rev().map(|letter| format!("{letter}:")).find(|letter| !std::path::Path::new(&format!(r"{letter}\")).exists()).unwrap();
        assert!(process::Command::new("subst").arg(&letter).arg(folder).status().unwrap().success());
        Self(letter)
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        let _ = process::Command::new("subst").args([&self.0, "/D"]).status();
    }
}

#[test]
fn files_of_another_drive_are_kept_there() {
    use residue_core::compare::{Change, Kind, What};
    let place = Place::new();
    let behind = place.root.join("Drive");
    fs::create_dir_all(behind.join("RSTest_Far").join("bin")).unwrap();
    fs::write(behind.join("RSTest_Far").join("bin").join("part.txt"), "library").unwrap();
    let drive = Drive::new(&behind);
    let far = format!(r"{}\RSTest_Far", drive.0);
    let found = residue_engine::recording::Found {
        change: Change { kind: Kind::Folder, what: What::Added, path: far.clone(), value: None, contents: 1, bytes: 7 }, owner: Owner::Program, before: None, role: None, certainty: None, entry: None,
    };
    let recording = Recordings::new(&place.setup).from_places("Far", &[found], true).unwrap();
    let removals = Removals::new(&place.setup);
    let removal = removals.remove(&recording.id, &[0]).unwrap();
    assert_eq!(removal.problems, []);
    assert!(!behind.join("RSTest_Far").exists() && behind.join("Residue removed").join(&removal.id).exists());
    assert_eq!(removals.restore(&removal.id).unwrap().problems, []);
    assert_eq!(fs::read_to_string(behind.join("RSTest_Far").join("bin").join("part.txt")).unwrap(), "library");
    assert!(!behind.join("Residue removed").exists(), "nothing is left on the other drive");
    let again = removals.remove(&recording.id, &[0]).unwrap();
    removals.discard(&again.id).unwrap();
    assert_eq!(fs::read_dir(&behind).unwrap().count(), 0);
}

#[test]
fn file_types_of_one_person_are_recorded() {
    let key = format!(r"HKCU\Software\Classes\RSTest_{}.type", process::id());
    registry::put(&key, "", &registry::text_data("type")).unwrap();
    let (keys, _) = registry::read(&[registry::Root { path: r"HKCU\Software".into() }], false);
    registry::remove_value(&key, "").unwrap();
    registry::remove_empty_key(&key).unwrap();
    assert!(keys.iter().any(|found| found.path == key));
}

#[test]
fn what_an_installer_left_is_found_removed_and_put_back_exactly() {
    let place = Place::new();
    let recordings = Recordings::new(&place.setup);
    let empty = place.state();
    let recording = recordings.start("  My app ").unwrap();
    assert_eq!((recording.name.as_str(), recording.stage), ("My app", Stage::Started));
    place.install();
    let installed = place.state();
    assert_eq!(recordings.finish(&recording.id, None, None).unwrap().stage, Stage::Finished);
    assert!(!place.setup.data.join("recordings").join(&recording.id).join("before.bin").exists(), "the state of the PC is not kept");

    let items = recordings.look(&recording.id).unwrap();
    let mine: Vec<_> = items.iter().filter(|item| item.found.owner == Owner::Program).collect();
    assert!(mine.iter().any(|item| item.found.change.path.ends_with(r"Apps\RSTest_App") && item.found.change.contents == 2));
    assert!(items.iter().any(|item| item.found.change.path.ends_with("own.txt") && item.found.owner == Owner::Unsure && item.refused.is_some()));

    let removals = Removals::new(&place.setup);
    // Asking for everything still leaves alone what the guard refuses.
    let removal = removals.remove(&recording.id, &(0..items.len() + 5).collect::<Vec<_>>()).unwrap();
    assert_eq!((removal.state, removal.problems.len()), (State::Removed, 1), "{:?}", removal.problems);
    assert!(removal.problems[0].path.ends_with("own.txt"));
    let (left, values) = place.state();
    assert_eq!(left.iter().map(|(path, _)| path).collect::<Vec<_>>(), empty.0.iter().map(|(path, _)| path).collect::<Vec<_>>());
    assert_eq!(values, empty.1);
    assert!(recordings.look(&recording.id).unwrap().iter().filter(|item| item.refused.is_none()).all(|item| !item.is_still_there));

    assert_eq!(removals.restore(&removal.id).unwrap().state, State::Restored);
    assert_eq!(place.state(), installed);
    assert_eq!(removals.restore(&removal.id).unwrap().problems, [], "undoing twice does nothing");
    assert_eq!(place.state(), installed);
}

#[test]
fn undo_never_replaces_something_newer() {
    let place = Place::new();
    let recordings = Recordings::new(&place.setup);
    let id = recordings.start("App").unwrap().id;
    place.install();
    recordings.finish(&id, None, None).unwrap();
    let removals = Removals::new(&place.setup);
    let removal = removals.remove(&id, &(0..20).collect::<Vec<_>>()).unwrap();
    let file = format!(r"{}\RSTest_App\app.exe", place.apps);
    fs::create_dir_all(format!(r"{}\RSTest_App", place.apps)).unwrap();
    fs::write(&file, "newer").unwrap();
    let restored = removals.restore(&removal.id).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "newer");
    assert_eq!((restored.state, restored.problems.len()), (State::Removed, 1), "it stays possible to try again");
    assert_eq!(fs::read_to_string(format!(r"{}\RSTest_App\bin\part.dll", place.apps)).unwrap(), "library");
}

#[test]
fn an_interrupted_removal_can_be_undone() {
    let place = Place::new();
    let recordings = Recordings::new(&place.setup);
    let id = recordings.start("App").unwrap().id;
    place.install();
    let installed = place.state();
    recordings.finish(&id, None, None).unwrap();
    let removals = Removals::new(&place.setup);
    let removal = removals.remove(&id, &(0..20).collect::<Vec<_>>()).unwrap();
    // As after a power cut: the plan still says "removing", and one file was never moved.
    let plan = place.setup.data.join("removed").join(&removal.id).join("removal.json");
    fs::write(&plan, fs::read_to_string(&plan).unwrap().replacen("\"removed\"", "\"removing\"", 1)).unwrap();
    assert_eq!(removals.list().unwrap()[0].state, State::Removing);
    removals.restore(&removal.id).unwrap();
    assert_eq!(place.state(), installed);
}

#[cfg(windows)]
#[test]
fn a_file_in_use_and_a_link_stay_where_they_are() {
    use std::os::windows::fs::OpenOptionsExt;
    let place = Place::new();
    let recordings = Recordings::new(&place.setup);
    let id = recordings.start("App").unwrap().id;
    place.install();
    let outside = place.root.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("precious.txt"), "keep").unwrap();
    let link = format!(r"{}\RSTest_Link", place.apps);
    assert!(process::Command::new("cmd").args(["/c", "mklink", "/J", &link]).arg(&outside).output().unwrap().status.success());
    recordings.finish(&id, None, None).unwrap();
    let held = fs::OpenOptions::new().read(true).share_mode(1).open(format!(r"{}\RSTest_App\app.exe", place.apps)).unwrap();
    let removal = Removals::new(&place.setup).remove(&id, &(0..20).collect::<Vec<_>>()).unwrap();
    assert_eq!(fs::read_to_string(outside.join("precious.txt")).unwrap(), "keep");
    assert!(removal.problems.iter().any(|problem| problem.path.ends_with("app.exe") && problem.why == "In use"), "{:?}", removal.problems);
    drop(held);
    assert_eq!(fs::read_to_string(format!(r"{}\RSTest_App\app.exe", place.apps)).unwrap(), "program");
    fs::remove_dir(link).unwrap();
}

#[test]
fn ids_from_outside_cannot_leave_our_folder() {
    let place = Place::new();
    for id in ["", "..", r"..\Apps", "C:", "1/2", "a"] {
        assert!(Recordings::new(&place.setup).forget(id).is_err());
        assert!(Removals::new(&place.setup).discard(id).is_err());
    }
    assert!(fs::exists(&place.apps).unwrap());
}
