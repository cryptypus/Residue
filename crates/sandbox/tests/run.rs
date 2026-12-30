//! Whole runs without a machine: both ends are on this PC, and the file is the sample of this project.

use std::{env, fs, io, path::{Path, PathBuf}, sync::Mutex, thread, time::Duration};

use residue_core::owner::Owner;
use residue_engine::{Setup, lists::Query, recording::Recordings};
use residue_platform::{files, line, registry};
use residue_sandbox::{
    guest::{self, Inside},
    host::{self, Live, Sample, Stage},
    words::{self, Ears, Mouth, Network, Options, Place, Run, ToGuest, ToHost, VERSION},
};

struct Root(PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn root(name: &str) -> Root {
    let root = env::temp_dir().join(format!("RSTest_Watching_Sandbox_{name}_{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    Root(root)
}

fn target() -> PathBuf {
    env::current_exe().unwrap().ancestors().find(|folder| folder.join("residue-probe64.dll").is_file()).expect("build the probe first").to_owned()
}

fn setup(root: &Path, side: &str) -> Setup {
    Setup {
        data: root.join(side),
        windows: env::var("SystemRoot").unwrap(),
        folders: vec![files::Root { path: root.join("Apps").to_string_lossy().into_owned(), depth: usize::MAX }],
        keys: vec![registry::Root { path: r"HKCU\Software\RSTest_Sandbox".into() }],
        only_tests: true,
    }
}

fn options(words: String) -> Options {
    Options { seconds: 30, network: Network::Off, opens_https: false, clicks: true, words, ..Options::default() }
}

#[test]
fn the_state_before_is_always_a_new_one() {
    let root = env::temp_dir().join(format!("RSTest_Before_{}", std::process::id()));
    fs::create_dir_all(root.join("Apps")).unwrap();
    let setup = setup(&root, "guest");
    guest::prepare(&setup).unwrap();
    // Like an update of the machine: its programs start again, and Windows went on meanwhile.
    fs::write(root.join("Apps").join("RSTest_new.txt"), "x").unwrap();
    let new = guest::prepare(&setup).unwrap();
    let recordings = Recordings::new(&setup);
    assert_eq!(recordings.list().unwrap().len(), 1);
    recordings.finish(&new.id, None, None).unwrap();
    assert!(recordings.changes(&new.id).unwrap().is_empty());
    fs::remove_dir_all(root).unwrap();
}

/// Runs the sample between the two ends of a line.
fn between(root: &Path, host_line: (Ears, Mouth), guest_line: (Ears, Mouth), words: String, live: &Live) -> io::Result<residue_engine::recording::Recording> {
    fs::create_dir_all(root.join("Apps")).unwrap();
    let inside = Inside { setup: setup(root, "guest"), probes: target(), files: root.join("files"), home: root.join("home"), is_machine: false, cable: Mutex::new(Err("There is no cable".into())) };
    thread::scope(|scope| {
        let guest = scope.spawn(|| {
            let before = guest::prepare(&inside.setup)?;
            guest::serve(guest_line.0, guest_line.1, &inside, &before)
        });
        let file = target().join("RSTest_Sample.exe");
        let sample = Sample { name: "RSTest_Sample.exe".into(), file: &file, link: None, sha256: "00".into(), options: options(words), rules: &[("RSTest_rules".into(), "rule RSTest_Wizard { strings: $a = \"installed by the wizard\" condition: $a }".into())], machine: "Test".into() };
        let recording = host::run(host_line, &setup(root, "host"), &sample, live);
        guest.join().unwrap()?;
        recording
    })
}

#[test]
fn an_installer_is_clicked_through_and_everything_arrives() {
    let root = root("wizard");
    let (one, other) = line::pair().unwrap();
    let live = Live::default();
    let recording = thread::scope(|scope| {
        scope.spawn(|| {
            while !live.now().1.has_ended && live.now().0 != Stage::Over {
                thread::sleep(Duration::from_millis(50));
            }
            // It goes on until somebody ends it.
            let ended = live.now().1.seconds;
            thread::sleep(Duration::from_secs(4));
            assert!(live.now().0 == Stage::Running && live.now().1.seconds >= ended + 2, "{:?}", live.now());
            live.stop();
        });
        between(&root.0, words::over_stream(one).unwrap(), words::over_stream(other).unwrap(), format!("wizard \"{}\"", root.0.join("Apps").display()), &live).unwrap()
    });

    let about = recording.sandbox.clone().unwrap();
    assert_eq!((about.ended.as_str(), about.gaps.as_slice()), ("Everything had ended", &[][..]), "{:?}", live.now());
    let (stage, state, pictures) = live.now();
    assert!(stage == Stage::Over && state.clicks == 4 && pictures > 1 && live.screen().is_some(), "{state:?} {pictures}");

    let host = setup(&root.0, "host");
    let run: Run = host::read(&host, &recording.id).unwrap();
    let pressed: Vec<&str> = run.shots.iter().filter_map(|shot| shot.pressed.as_deref()).collect();
    assert!(pressed.iter().any(|name| name.contains("Install")) && run.shots.len() > 1, "{:?}", run.shots);
    // The X of a window would end the installer. The sample has a second window for that.
    assert_eq!(pressed, ["I accept the agreement", "Next >", "Install", "Finish"]);
    let dropped = run.dropped.iter().position(|file| file.path.ends_with("RSTest_installed.txt")).unwrap();
    let folder = host::folder_of(&host, &recording.id).unwrap();
    assert_eq!(fs::read_to_string(folder.join("dropped").join(format!("{dropped}.bin"))).unwrap(), "installed by the wizard");
    assert!(!folder.join("incoming").exists());

    // It can be read like any other, but nothing in it is looked for on this PC.
    let recordings = Recordings::new(&host);
    let items = recordings.look(&recording.id).unwrap();
    assert!(items.iter().any(|item| item.found.change.path.ends_with("RSTest_App") && item.found.owner == Owner::Program) && items.iter().all(|item| item.refused.is_some() && !item.is_still_there), "{items:?}");
    let timeline = recordings.timeline(&recording.id).unwrap();
    assert!(timeline.page(&Query { search: "RSTest_installed.txt".into(), ..Query::default() }).unwrap().fitting > 0);
}

#[test]
fn a_shared_folder_works_as_well_and_a_run_can_be_stopped() {
    let root = root("folder");
    let shared = root.0.join("shared");
    let line = |is_host| words::over_folder(&shared, is_host, Duration::from_secs(30)).unwrap();
    let live = Live::default();
    let recording = thread::scope(|scope| {
        scope.spawn(|| {
            while live.now().1.seconds < 2 {
                thread::sleep(Duration::from_millis(50));
            }
            live.stop();
        });
        between(&root.0, line(true), line(false), "wait".into(), &live).unwrap()
    });
    assert_eq!(recording.sandbox.unwrap().ended, "Stopped");
    assert!(fs::read_dir(&shared).unwrap().count() < 3, "what was read is taken away");
}

/// What a file that took over the machine could send.
fn hostile(name: &str, say: impl FnOnce(&mut Mouth) -> io::Result<()> + Send) -> (Root, io::Result<residue_engine::recording::Recording>) {
    let root = root(name);
    let (one, other) = line::pair().unwrap();
    let (host_line, (mut ears, mut mouth)) = (words::over_stream(one).unwrap(), words::over_stream(other).unwrap());
    let file = root.0.join("RSTest_file.bin");
    fs::write(&file, b"x").unwrap();
    let result = thread::scope(|scope| {
        scope.spawn(move || {
            let _ = mouth.say(&ToHost::Ready(VERSION, String::new()));
            while !matches!(ears.hear::<ToGuest>(), Ok(ToGuest::Go) | Err(_)) {}
            let _ = say(&mut mouth);
        });
        let sample = Sample { name: "x".into(), file: &file, link: None, sha256: String::new(), options: options(String::new()), rules: &[], machine: "Test".into() };
        host::run(host_line, &setup(&root.0, "host"), &sample, &Live::default())
    });
    (root, result)
}

#[test]
fn lies_from_the_machine_do_no_harm() {
    let is_refused = |name: &str, say: &(dyn Fn(&mut Mouth) -> io::Result<()> + Sync)| {
        let (root, result) = hostile(name, |mouth| say(mouth));
        assert!(result.is_err(), "{name}");
        let left: Vec<_> = fs::read_dir(root.0.join("host").join("recordings")).unwrap().flatten().collect();
        assert!(left.is_empty(), "{name} left {left:?}");
    };
    is_refused("too_large", &|mouth| mouth.say(&ToHost::File(Place::Run, u64::MAX)));
    is_refused("too_much", &|mouth| {
        mouth.say(&ToHost::File(Place::Run, 3))?;
        mouth.say(&ToHost::Piece(vec![0; 4]))
    });
    is_refused("twice", &|mouth| {
        mouth.say(&ToHost::File(Place::Screen(1), 0))?;
        mouth.say(&ToHost::File(Place::Screen(1), 0))
    });
    is_refused("unfinished", &|mouth| {
        mouth.say(&ToHost::File(Place::Steps, 10))?;
        mouth.say(&ToHost::Done)
    });
    is_refused("no_file", &|mouth| mouth.say(&ToHost::Piece(vec![1])));
    is_refused("nothing", &|mouth| mouth.say(&ToHost::Done));
    is_refused("cut", &|_| Ok(()));

    // Rubbish in every place is left out, and said.
    let (_root, result) = hostile("rubbish", |mouth| {
        let run = serde_json::to_vec(&Run { ended: "a\u{202e}\n".repeat(1000), dropped: vec![words::Dropped { path: r"..\..\x".into(), size: 1, is_kept: true }], ..Run::default() }).unwrap();
        for (place, bytes) in [(Place::Steps, vec![7; 999]), (Place::Names, vec![0xff; 50]), (Place::Stacks, vec![0xff; 50]), (Place::Details, vec![1]), (Place::About, b"{}".to_vec()), (Place::Activity, b"[".to_vec()), (Place::Changes, vec![]), (Place::Run, run)] {
            mouth.say(&ToHost::File(place, bytes.len() as u64))?;
            mouth.say(&ToHost::Piece(bytes))?;
        }
        mouth.say(&ToHost::Done)
    });
    let recording = result.unwrap();
    let about = recording.sandbox.unwrap();
    assert!(about.gaps.len() == 3 && about.ended.len() < 1000 && !about.ended.contains('\n'), "{about:?}");
}
