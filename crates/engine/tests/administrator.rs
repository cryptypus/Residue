//! Watches the sample program for real. Run by scripts/test-administrator.ps1, because Windows allows this only to administrators.

use std::{env, fs, path::PathBuf, process::Command, thread, time::Duration};

use residue_core::{activity::Did, compare::{Change, Kind, What}, owner::Owner};
use residue_engine::{Setup, lists::Query, recording::{Found, Recordings}, removal::{Removals, State}, watching::{Installer, Watching}};
use residue_platform::{files, registry, services::{self, Settings}};

#[test]
#[ignore = "needs administrator rights: scripts/test-administrator.ps1"]
fn everything_the_sample_does_is_seen() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Watched");
    fs::create_dir_all(&folder).unwrap();
    let program = folder.join("RSTest_Sample.exe");
    let sample = env::current_exe().unwrap().ancestors().map(|folder| folder.join("RSTest_Sample.exe")).find(|file| file.exists());
    fs::copy(sample.expect("build the workspace first"), &program).unwrap();
    let mut sample = Command::new(&program).arg("busy").arg(&folder).spawn().unwrap();
    thread::sleep(Duration::from_millis(500));
    let watching = Watching::new(&setup(&folder), &probe());
    watching.start("one", program.to_str().unwrap()).unwrap();
    assert!(sample.wait().unwrap().success());
    // Events arrive up to a second late.
    thread::sleep(Duration::from_secs(3));
    let (seen, progress) = watching.so_far("one").unwrap();
    println!("{} files, {} keys, {} contacts, {} lines, {} lost", seen.files.len(), seen.keys.len(), seen.contacts.len(), seen.lines.len(), seen.lost);
    for line in seen.lines.iter().rev() {
        println!("{:3} s  {:?}  {}", line.at, line.what, line.name);
    }
    let did = |what: Did, name: &str| assert!(seen.lines.iter().any(|line| line.what == what && line.name.ends_with(name)), "{what:?} {name}");
    did(Did::WroteFile, "RSTest_notes.txt");
    did(Did::DeletedFile, "RSTest_moved.txt");
    did(Did::ChangedValue, r"HKCU\Software\RSTest_Sample\RSTest_Value");
    did(Did::Contacted, "127.0.0.1");
    did(Did::StartedProgram, "RSTest_Sample.exe");
    did(Did::WroteFile, "RSTest_child.txt");
    let notes = seen.files.iter().find(|file| file.path.ends_with("RSTest_notes.txt")).unwrap();
    assert_eq!((notes.written, notes.read), (5000, 5000));
    assert!(progress.is_over);
    let (.., timeline) = watching.stop("one").unwrap();
    assert!(watching.so_far("one").is_none());
    // Both sources are there, and nothing is told twice.
    let count = |search: &str| timeline.page(&Query { search: search.into(), ..Query::default() }).unwrap().fitting;
    println!("{} steps: {} from the app, {} from Windows", timeline.len(), count("source:app"), count("source:windows"));
    assert!(count("source:app") > 0 && count("source:windows action:sent") > 0);
    assert_eq!(count("action:deletedFile target:RSTest_moved.txt"), 1);
    assert_eq!(count(r"action:startedProcess target:RSTest_Sample.exe"), 1);
    drop(timeline);
    fs::remove_dir_all(&folder).unwrap();
}

fn probe() -> PathBuf {
    env::current_exe().unwrap().ancestors().find(|folder| folder.join("residue-probe64.dll").is_file()).expect("build the probe first").to_owned()
}

fn setup(root: &std::path::Path) -> Setup {
    Setup {
        data: root.join("data"),
        windows: env::var("SystemRoot").unwrap(),
        folders: vec![files::Root { path: root.join("Apps").to_string_lossy().into_owned(), depth: usize::MAX }],
        keys: vec![registry::Root { path: r"HKCU\Software\RSTest_Brought".into() }],
        only_tests: true,
    }
}

/// The service is never started. It stays for a second.
#[test]
#[ignore = "needs administrator rights: scripts/test-administrator.ps1"]
fn a_service_goes_and_comes_back_as_it_was() {
    const NAME: &str = "RSTest_Service";
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Serving");
    let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{NAME}");
    if services::settings(NAME).unwrap().is_some() {
        services::remove(NAME).unwrap();
    }
    let settings = Settings {
        title: "RSTest_ Service".into(), kind: 0x10, start: 3, on_error: 1, command: format!(r#""{}\RSTest_Nothing.exe" --serve"#, root.display()),
        group: String::new(), needs: vec!["RpcSs".into(), "Tcpip".into()], account: r"NT AUTHORITY\LocalService".into(), rights: vec![],
    };
    services::create(NAME, &settings).unwrap();
    let made = services::settings(NAME).unwrap().unwrap();
    assert_eq!((&made.command, &made.needs, &made.account), (&settings.command, &settings.needs, &settings.account));
    registry::put(&key, "Description", &registry::text_data("Does nothing")).unwrap();
    registry::put(&format!(r"{key}\Parameters"), "Port", &registry::Data { kind: 4, bytes: vec![1, 0, 0, 0] }).unwrap();

    let setup = setup(&root);
    let found = Found { change: Change { kind: Kind::Key, what: What::Added, path: key.clone(), value: None, contents: 0, bytes: 0 }, owner: Owner::Program, before: None, role: None, certainty: None, entry: None };
    let recording = Recordings::new(&setup).from_places("Service", &[found], true).unwrap();
    let removal = Removals::new(&setup).remove(&recording.id, &[0]).unwrap();
    assert_eq!(removal.problems, []);
    assert_eq!(services::settings(NAME).unwrap(), None);
    let back = Removals::new(&setup).restore(&removal.id).unwrap();
    assert_eq!((back.state, back.problems), (State::Restored, vec![]));
    assert_eq!(services::settings(NAME).unwrap(), Some(made));
    assert_eq!(registry::text(&key, "Description").as_deref(), Some("Does nothing"));
    assert_eq!(registry::number(&format!(r"{key}\Parameters"), "Port"), Some(1));
    services::remove(NAME).unwrap();
    fs::remove_dir_all(&root).unwrap();
}

/// Windows tells of a new program after it was let in. The watch has to outlast that.
#[test]
#[ignore = "needs administrator rights: scripts/test-administrator.ps1"]
fn a_program_that_keeps_running_is_not_over() {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Waiting");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let program = folder.join("RSTest_Sample.exe");
    let sample = env::current_exe().unwrap().ancestors().map(|folder| folder.join("RSTest_Sample.exe")).find(|file| file.exists());
    fs::copy(sample.expect("build the workspace first"), &program).unwrap();
    let watching = Watching::new(&setup(&folder), &probe());
    let program = program.to_str().unwrap();
    watching.open("waits", program, program, "wait", &folder.join("timeline")).unwrap();
    let mut early = None;
    for turn in 0..40 {
        thread::sleep(Duration::from_millis(100));
        if watching.so_far("waits").unwrap().1.is_over {
            early.get_or_insert(turn);
        }
    }
    let id = watching.so_far("waits").unwrap().1.processes[0].id;
    let ended = Command::new("taskkill").args(["/F", "/PID", &id.to_string()]).output().unwrap().status.success();
    thread::sleep(Duration::from_secs(3));
    let progress = watching.so_far("waits").unwrap().1;
    drop(watching.stop("waits"));
    let _ = fs::remove_dir_all(&folder);
    assert_eq!(early, None, "it was still running");
    assert!(ended && progress.is_over);
}

#[test]
#[ignore = "needs administrator rights: scripts/test-administrator.ps1"]
fn an_installer_is_followed_from_its_start() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("RSTest_Installing");
    let _ = fs::remove_dir_all(&root);
    let (home, key) = (root.join("Apps").join("RSTest_Brought"), r"HKCU\Software\RSTest_Brought\RSTest_Fern");
    fs::create_dir_all(root.join("Apps")).unwrap();
    let program = root.join("RSTest_Bringer.exe");
    let sample = env::current_exe().unwrap().ancestors().map(|folder| folder.join("RSTest_Sample.exe")).find(|file| file.exists());
    fs::copy(sample.expect("build the workspace first"), &program).unwrap();
    fs::write(root.join("RSTest_Bringer.txt"), format!("{}\n{key}", home.display())).unwrap();
    let setup = setup(&root);
    let (recordings, watching) = (Recordings::new(&setup), Watching::new(&setup, &probe()));
    let recording = recordings.start("Brought").unwrap();
    watching.install(&recording.id, &Installer::new(program.to_str().unwrap(), true).unwrap(), "Brought", &recordings.timeline_folder(&recording.id).unwrap()).unwrap();
    for _ in 0..100 {
        if watching.so_far(&recording.id).is_some_and(|(_, progress)| progress.is_over) {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    // Events arrive up to a second late.
    thread::sleep(Duration::from_secs(3));
    let (seen, progress) = watching.so_far(&recording.id).unwrap();
    for line in seen.lines.iter().rev() {
        println!("{:3} s  {:?}  {}", line.at, line.what, line.name);
    }
    let (seen, _, timeline) = watching.stop(&recording.id).unwrap();
    recordings.finish(&recording.id, Some(&seen), Some(&timeline)).unwrap();
    drop(timeline);
    let changes = recordings.changes(&recording.id).unwrap();
    registry::remove_value(key, "Path").unwrap();
    registry::remove_empty_key(key).unwrap();
    registry::remove_empty_key(r"HKCU\Software\RSTest_Brought").unwrap();
    fs::remove_dir_all(&root).unwrap();
    assert!(progress.is_over, "it has closed");
    assert!(seen.lines.iter().any(|line| line.what == Did::WroteFile && line.name.ends_with("part.txt")));
    assert!(changes.iter().any(|item| item.owner == Owner::Program && item.change.path == home.to_string_lossy()));
}
