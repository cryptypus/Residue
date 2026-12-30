//! Whole watches of the sample program of this project. Without administrator rights only the probe tells something.

use std::{env, fs, path::{Path, PathBuf}, process::Command, thread, time::{Duration, Instant}};

use residue_core::{activity::{Activity, Did}, steps::Group};
use residue_engine::{Setup, lists::{Filter, Page, Query}, memory::{Held, HeldKind, WordKind}, plan::{Plan, Sort}, reader::Reader, recording::Recordings, timeline::{Depth, Timeline}, watching::{Installer, Progress, Watching}};
use residue_platform::{files, processes, registry, system};

struct Place {
    root: PathBuf,
    program: String,
    watching: Watching,
}

fn target() -> PathBuf {
    env::current_exe().unwrap().ancestors().find(|folder| folder.join("residue-probe64.dll").is_file()).expect("build the probe first").to_owned()
}

fn place(name: &str) -> Place {
    place_in(env::temp_dir(), name)
}

fn place_in(folder: PathBuf, name: &str) -> Place {
    place_of(folder, name, "RSTest_Sample.exe")
}

fn place_of(folder: PathBuf, name: &str, sample: &str) -> Place {
    let root = folder.join(format!("RSTest_Watching_{name}_{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let program = root.join("RSTest_Sample.exe");
    fs::copy(target().join(sample), &program).unwrap();
    let setup = Setup {
        data: root.join("data"),
        windows: env::var("SystemRoot").unwrap(),
        folders: vec![files::Root { path: root.join("Apps").to_string_lossy().into_owned(), depth: usize::MAX }],
        keys: vec![registry::Root { path: format!(r"HKCU\Software\RSTest_{name}") }],
        only_tests: true,
    };
    Place { watching: Watching::new(&setup, &target()), program: program.to_string_lossy().into_owned(), root }
}

impl Place {
    fn until_over(&self, id: &str) -> (Activity, Progress) {
        let start = Instant::now();
        loop {
            let (activity, progress) = self.watching.so_far(id).unwrap();
            if progress.is_over {
                if let Ok(problem) = fs::read_to_string(self.root.join("RSTest_problem.txt")) {
                    panic!("the sample failed: {problem}");
                }
                return (activity, progress);
            }
            assert!(start.elapsed() < Duration::from_secs(40), "it does not end: {progress:?}");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.watching.stop_all();
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn find(timeline: &Timeline, search: &str) -> Page {
    timeline.page(&Query { search: search.into(), ..Query::default() }).unwrap()
}

fn is_new(timeline: &Timeline, search: &str) {
    let wanted = search.split(' ').next().unwrap();
    assert!(find(timeline, search).fitting > 0, "nothing found for {search}, only:\n{}", timeline.text(&Query { search: wanted.into(), ..Query::default() }, &[]).unwrap());
}

#[test]
fn a_started_app_is_seen_from_its_first_instruction() {
    whole(&place("launch"));
}

#[test]
fn a_32_bit_app_is_seen_from_its_first_instruction() {
    whole(&place_of(env::temp_dir(), "launch32", "RSTest_Sample32.exe"));
}

fn whole(place: &Place) {
    place.watching.launch("one", &place.program, &format!("calls \"{}\"", place.root.display())).unwrap();
    place.until_over("one");
    let (activity, progress, timeline) = place.watching.stop("one").unwrap();
    timeline.finish().unwrap();
    assert_eq!(progress.lost, 0);
    let [app, waiting, child] = progress.processes.as_slice() else { panic!("{:?}", progress.processes) };
    assert!(progress.processes.iter().all(|process| process.depth == Depth::Whole), "{:?}", progress.processes);
    assert_eq!((app.exit, waiting.parent, child.parent, child.exit), (Some(0), app.id, app.id, Some(0)));
    for search in [
        "action:createdFile target:RSTest_first.txt", "action:wroteFile target:RSTest_notes.txt size:5000", "action:readFile target:RSTest_notes.txt size:5000", "action:renamedFile target:RSTest_moved.txt note:RSTest_notes.txt", "action:deletedFile target:RSTest_moved.txt",
        r"action:createdKey target:HKCU\Software\RSTest_Calls", "action:setValue note:RSTest_Value", "action:deletedValue note:RSTest_Value", "action:deletedKey target:RSTest_Calls",
        "action:startedProcess target:RSTest_Sample.exe note:wait", "action:stoppedProcess target:RSTest_Sample.exe", "action:madeRunnable", "action:wroteMemory target:RSTest_Sample.exe size:9", "action:changedMemory",
        "action:lookedUp target:localhost note:127.0.0.1", "action:openedClipboard", "action:readClipboard", "action:readScreen", "action:watchedInput target:keyboard", "action:choseAlgorithm target:AES", "action:protectedData", "action:usedTasks",
        "action:openedService target:RSTest_NoSuchService result:failed", "action:loaded target:kernel32.dll", "action:startedProcess note:•••",
    ] {
        is_new(&timeline, search);
    }
    // The child is followed as well, and nothing of a parent that only starts it looks like an attack.
    is_new(&timeline, &format!("process:{} action:wroteFile target:RSTest_child.txt", child.id));
    // Tools that load themselves into every program of this PC do the same, and are told apart by their library.
    let writes = find(&timeline, "action:wroteMemory").rows.into_iter().map(|row| timeline.detail(row.index).unwrap().stack);
    let is_own = |frame: &String| ["rstest_sample", "kernel", "ntdll"].iter().any(|own| frame.to_lowercase().starts_with(own));
    let own: Vec<_> = writes.filter(|stack| stack.iter().all(is_own)).collect();
    assert_eq!(own.len(), 1, "{:#?}", find(&timeline, "action:wroteMemory").rows.into_iter().map(|row| timeline.detail(row.index).unwrap().stack).collect::<Vec<_>>());
    assert!(own[0][0].starts_with("KERNELBASE.dll!WriteProcessMemory+"), "{own:#?}");
    for secret in ["RSTest_secret_content", "RSTest_secret_word"] {
        assert_eq!(find(&timeline, secret).fitting, 0, "{secret}");
    }
    // The summary comes from the same steps.
    let notes = activity.files.iter().find(|file| file.path.ends_with("RSTest_notes.txt")).unwrap();
    assert_eq!((notes.written, notes.read, notes.is_new), (5000, 5000, true));
    assert!(activity.lines.iter().any(|line| line.what == Did::StartedProgram && line.name.ends_with("RSTest_Sample.exe")));
    // One step in full.
    let page = find(&timeline, "action:wroteFile target:RSTest_notes.txt");
    let detail = timeline.detail(page.rows[0].index).unwrap();
    assert_eq!((detail.call.as_deref(), detail.result.as_deref()), (Some("ntdll.dll!NtWriteFile"), Some("0")));
    assert!(detail.args.iter().any(|(name, value)| name == "length" && value == "5000") && detail.took.is_some());
    assert!(detail.stack.iter().any(|frame| frame.starts_with("RSTest_Sample.exe+")));
    // Steps follow each other in time, also over process borders.
    let times: Vec<u64> = (0..timeline.len() / 200 + 1).flat_map(|page| timeline.page(&Query { start: page * 200, ..Query::default() }).unwrap().rows).map(|row| row.data["time"].as_u64().unwrap()).collect();
    assert_eq!(times.len(), timeline.len());
    assert!(times.is_sorted());
}

#[test]
fn unpacked_code_is_found_in_memory() {
    unpacked(&place("unpack"), "code64");
}

#[test]
fn unpacked_32_bit_code_is_found_in_memory() {
    unpacked(&place_of(env::temp_dir(), "unpack32", "RSTest_Sample32.exe"), "code32");
}

#[test]
fn reading_memory_is_told_until_it_is_done() {
    let place = place("reading");
    place.watching.launch("one", &place.program, "wait").unwrap();
    let is_reading = || place.watching.so_far("one").unwrap().1.is_reading_memory;
    assert!(!is_reading());
    place.watching.look_at_memory("one").unwrap();
    let timeline = place.watching.timeline("one").unwrap();
    let begun = std::time::Instant::now();
    // It is said all the time until something was taken, and until that is searched.
    while !timeline.has_unread_memory() {
        assert!(is_reading() && begun.elapsed().as_secs() < 7, "{:?}", begun.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(is_reading());
    timeline.read_memory(&[]);
    while is_reading() {
        timeline.read_memory(&[]);
        assert!(begun.elapsed().as_secs() < 15);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    place.watching.stop("one").unwrap();
}

fn unpacked(place: &Place, ending: &str) {
    // The program in it is one of our own files that has nothing to do with the sample.
    fs::copy(target().join("residue-probe32.dll"), place.root.join("RSTest_inlay.bin")).unwrap();
    place.watching.launch("one", &place.program, &format!("unpack \"{}\"", place.root.display())).unwrap();
    let (_, progress) = place.until_over("one");
    assert_eq!(progress.processes[0].exit, Some(0), "{:x?}", progress.processes);
    assert_eq!(fs::read_to_string(place.root.join("RSTest_unpacked.txt")).unwrap(), format!("70 {}", fs::metadata(place.root.join("RSTest_inlay.bin")).unwrap().len()));
    let (.., timeline) = place.watching.stop("one").unwrap();
    assert!(timeline.has_unread_memory());
    let rule = r#"rule Gate { strings: $a = "RSTest_gate" condition: $a } rule Answer { strings: $a = { b8 2a 00 00 00 c3 } condition: $a at 0 }"#;
    timeline.read_memory(&[("mine.yar".into(), rule.into())]);
    assert!(!timeline.has_unread_memory());
    let held = timeline.held();
    let of = |kind: HeldKind| held.iter().filter(|held| held.kind == kind).collect::<Vec<_>>();
    let [code] = of(HeldKind::Code)[..] else { panic!("{held:#?}") };
    assert!(code.path.ends_with(ending) && code.size == 4096 && code.rules == ["Answer"] && code.process.starts_with("RSTest_Sample.exe "), "{code:?}");
    let [changed] = of(HeldKind::Changed)[..] else { panic!("{held:#?}") };
    assert!(changed.source.ends_with("RSTest_Sample.exe") && changed.path.ends_with("mapped"), "{changed:?}");
    let [program] = of(HeldKind::Program)[..] else { panic!("{held:#?}") };
    let [copy] = of(HeldKind::Copy)[..] else { panic!("{held:#?}") };
    assert_eq!(fs::read(&copy.path).unwrap(), fs::read(place.root.join("RSTest_inlay.bin")).unwrap());
    // All of them can be looked at like files.
    let reader = Reader::new().unwrap();
    let functions = |held: &Held| reader.functions(Path::new(&held.path), &[]).unwrap().functions;
    assert_eq!(functions(code)[0].address, u64::from_str_radix(&code.address[2..], 16).unwrap());
    assert!(functions(program).len() > 10 && functions(changed).len() > 100);
    assert!(reader.report(Path::new(&program.path), &[], &[]).unwrap().report.unwrap().exports.iter().any(|export| export.name == "GetFileVersionInfoW"));
    // An address from memory, without what it carries.
    let words = timeline.words_in_memory();
    assert!(words.iter().any(|word| word.kind == WordKind::Url && word.text.starts_with("https://unpacked.residue.example/RSTest_gate")), "{words:?}");
    assert!(words.iter().all(|word| !word.text.contains("RSTest_secret_token")), "{words:?}");
    for search in ["action:heldCode", "action:heldProgram", "action:changedCode note:RSTest_Sample.exe"] {
        is_new(&timeline, search);
    }
    // Nothing but the pieces stays on the disk.
    let kept = timeline.held().iter().map(|held| Path::new(&held.path).parent().unwrap().to_owned()).collect::<std::collections::HashSet<_>>();
    let there = fs::read_dir(Path::new(&code.path).ancestors().nth(2).unwrap()).unwrap().map(|entry| entry.unwrap().path()).collect::<std::collections::HashSet<_>>();
    assert_eq!(kept, there);
}

#[test]
fn a_running_app_can_be_joined_and_goes_on_afterwards() {
    join(&place("join"));
}

#[test]
fn a_running_32_bit_app_can_be_joined() {
    join(&place_of(env::temp_dir(), "join32", "RSTest_Sample32.exe"));
}

fn join(place: &Place) {
    let mut app = Command::new(&place.program).arg("busy").arg(&place.root).spawn().unwrap();
    thread::sleep(Duration::from_millis(300));
    place.watching.start("one", &place.program).unwrap();
    let (.., progress) = place.watching.so_far("one").unwrap();
    assert_eq!(progress.processes[0].depth, Depth::Joined);
    place.until_over("one");
    assert!(app.wait().unwrap().success());
    let (activity, _, timeline) = place.watching.stop("one").unwrap();
    is_new(&timeline, "action:wroteFile target:RSTest_notes.txt");
    is_new(&timeline, "action:connected target:127.0.0.1");
    assert!(activity.contacts.iter().any(|contact| contact.address == "127.0.0.1"));

    // Stopping in the middle does no harm.
    let mut app = Command::new(&place.program).arg("busy").arg(&place.root).spawn().unwrap();
    thread::sleep(Duration::from_millis(300));
    place.watching.start("two", &place.program).unwrap();
    place.watching.stop("two").unwrap();
    // The library is still in it from before.
    place.watching.start("three", &place.program).unwrap();
    let (.., progress) = place.watching.so_far("three").unwrap();
    if !system::is_administrator() {
        assert_eq!(place.watching.start("four", &place.program).unwrap_err().to_string(), "It is already being watched");
    }
    assert_eq!(progress.processes[0].depth, Depth::Joined);
    assert_eq!(progress.processes[0].unwatched, Vec::<String>::new());
    place.until_over("three");
    assert!(app.wait().unwrap().success());
    let (.., timeline) = place.watching.stop("three").unwrap();
    is_new(&timeline, "action:wroteFile target:RSTest_notes.txt");
}

#[test]
fn a_crash_is_told_and_remembered() {
    let place = place("crash");
    place.watching.launch("one", &place.program, "crash").unwrap();
    let (_, progress) = place.until_over("one");
    assert_eq!(progress.processes[0].exit, Some(0xc000_0005));
    let (.., timeline) = place.watching.stop("one").unwrap();
    is_new(&timeline, "action:ended result:failed note:0xc0000005");
    if !system::is_administrator() {
        // Only the events of Windows are left, and they are not for everybody.
        let error = place.watching.launch("two", &place.program, "crash").unwrap_err().to_string();
        assert!(error.contains("crashed with the probe"), "{error}");
    }
    place.watching.trust(&place.program).unwrap();
    place.watching.launch("two", &place.program, "wait").unwrap();
    let (_, progress, _) = place.watching.stop("two").unwrap();
    // It still waits, and it is ours.
    let _ = Command::new("taskkill").args(["/F", "/PID", &progress.processes[0].id.to_string()]).output();
}

#[test]
fn an_installer_keeps_its_timeline() {
    let place = place("install");
    let folder = place.root.join("kept");
    let installer = Installer::new(&place.program, true).unwrap();
    place.watching.install("one", &installer, "RSTest Install", &folder).unwrap();
    place.until_over("one");
    let (.., timeline) = place.watching.stop("one").unwrap();
    timeline.finish().unwrap();
    let count = timeline.len();
    drop(timeline);
    assert!(count > 20);
    assert_eq!(Timeline::open(&folder).unwrap().len(), count);
}

#[test]
fn many_calls_at_once_are_all_kept() {
    let place = place("many");
    const COUNT: usize = 100_000;
    let start = Instant::now();
    place.watching.launch("one", &place.program, &format!("many \"{}\" {COUNT}", place.root.display())).unwrap();
    place.until_over("one");
    let took = start.elapsed();
    let (_, progress, timeline) = place.watching.stop("one").unwrap();
    let page = timeline.page(&Query { filters: vec![Filter { field: "action".into(), value: "openedFile".into() }], search: "RSTest_many".into(), ..Query::default() }).unwrap();
    println!("{} steps in {took:?}, {} lost", timeline.len(), progress.lost);
    // Never silently: what is not there is counted.
    assert!(page.fitting as u64 + progress.lost >= COUNT as u64, "{} opened, {} lost", page.fitting, progress.lost);
}

#[test]
fn a_comparison_adds_what_nobody_was_seen_making() {
    // Changes in the temp folder count as background, so this one works elsewhere.
    let place = place_in(PathBuf::from(env!("CARGO_TARGET_TMPDIR")), "compare");
    let apps = place.root.join("Apps");
    fs::create_dir_all(&apps).unwrap();
    let setup = Setup {
        data: place.root.join("data"), windows: env::var("SystemRoot").unwrap(), folders: vec![files::Root { path: apps.to_string_lossy().into_owned(), depth: usize::MAX }], keys: vec![], only_tests: true,
    };
    let recordings = Recordings::new(&setup);
    let recording = recordings.start("RSTest_Compared").unwrap();
    let (home, bringer) = (apps.join("RSTest_Brought"), place.root.join("RSTest_Bringer.exe"));
    fs::copy(&place.program, &bringer).unwrap();
    let key = format!(r"HKCU\Software\RSTest_compare_{}", std::process::id());
    fs::write(place.root.join("RSTest_Bringer.txt"), format!("{}\n{key}", home.display())).unwrap();
    let folder = recordings.timeline_folder(&recording.id).unwrap();
    place.watching.install(&recording.id, &Installer::new(bringer.to_str().unwrap(), true).unwrap(), "RSTest Brought", &folder).unwrap();
    place.until_over(&recording.id);
    // Somebody else, whom no probe watches.
    fs::write(apps.join("RSTest_silent.txt"), "x").unwrap();
    let (activity, _, timeline) = place.watching.stop(&recording.id).unwrap();
    recordings.finish(&recording.id, Some(&activity), Some(&timeline)).unwrap();
    drop(timeline);
    registry::remove_value(&key, "Path").unwrap();
    registry::remove_empty_key(&key).unwrap();
    let timeline = Timeline::open(&folder).unwrap();
    is_new(&timeline, "source:app action:createdFile target:RSTest_Brought");
    let found = find(&timeline, "source:snapshot");
    assert_eq!(found.fitting, 1, "{:#?}", found.rows);
    assert!(found.rows[0].data["target"].as_str().unwrap().ends_with("RSTest_silent.txt"));
}

fn quiet(sort: Sort) -> Plan {
    Plan { sort, ..Plan::default() }
}

#[test]
fn a_plan_decides_what_is_recorded() {
    let place = place("plan");
    let folder = place.root.join("kept");
    let plan = Plan { skips: vec![Group::Registry, Group::Clipboard], reads: false, memory: false, words: format!("calls \"{}\"", place.root.display()), ..quiet(Sort::App) };
    place.watching.record("one", &place.program, "RSTest Plan", &plan, &folder).unwrap();
    place.until_over("one");
    let (activity, _, timeline) = place.watching.stop("one").unwrap();
    timeline.finish().unwrap();
    for search in ["action:wroteFile target:RSTest_notes.txt", "action:startedProcess", "action:lookedUp target:localhost"] {
        is_new(&timeline, search);
    }
    for search in ["group:registry", "action:readFile", "action:openedFile", "action:readClipboard", "action:heldCode"] {
        assert_eq!(find(&timeline, search).fitting, 0, "{search}");
    }
    assert!(activity.keys.is_empty() && !activity.files.is_empty());
}

#[test]
fn a_recording_stops_after_its_time() {
    let place = place("limit");
    let plan = Plan { seconds: 2, words: "wait".into(), ..quiet(Sort::App) };
    place.watching.record("one", &place.program, "RSTest Limit", &plan, &place.root.join("kept")).unwrap();
    assert!(!place.watching.so_far("one").unwrap().1.is_over);
    let start = Instant::now();
    let (activity, _) = place.until_over("one");
    assert!(start.elapsed() < Duration::from_secs(4) && activity.seconds == 2, "{:?}, {} s", start.elapsed(), activity.seconds);
    let id = place.watching.stop("one").unwrap().1.processes[0].id;
    // It only stops listening. The app itself goes on.
    let still = processes::all().unwrap().into_iter().find(|process| process.id == id);
    assert!(still.is_some_and(|process| process.name == "RSTest_Sample.exe"));
    Command::new("taskkill").args(["/f", "/pid", &id.to_string()]).output().unwrap();
}

#[test]
fn nothing_goes_in_when_it_is_watched_from_outside() {
    let place = place("outside");
    let plan = Plan { probe: false, words: "wait".into(), ..quiet(Sort::Game) };
    let started = place.watching.record("one", &place.program, "RSTest Outside", &plan, &place.root.join("kept"));
    if system::is_administrator() {
        started.unwrap();
        let (_, progress, _) = place.watching.stop("one").unwrap();
        assert!(progress.processes.iter().all(|process| matches!(process.depth, Depth::Outside(_))));
        Command::new("taskkill").args(["/f", "/pid", &progress.processes[0].id.to_string()]).output().unwrap();
    } else {
        // Seeing nothing at all is no recording. It is refused before the program does anything.
        assert!(started.unwrap_err().to_string().starts_with("Needs administrator rights"));
        assert!(place.watching.so_far("one").is_none());
    }
}

/// The command processor under a name of ours, because test builds let the probe into nothing else.
#[test]
fn what_a_script_does_is_seen() {
    let place = place("script");
    let shell = place.root.join("RSTest_cmd.exe");
    fs::copy(PathBuf::from(env::var("SystemRoot").unwrap()).join(r"System32\cmd.exe"), &shell).unwrap();
    let script = place.root.join("RSTest_script.cmd");
    fs::write(&script, "@echo hello> RSTest_made.txt\r\n@RSTest_Sample.exe child \"%~dp0.\"\r\n@del RSTest_made.txt\r\n").unwrap();
    let plan = Plan { words: format!("/d /s /c \"\"{}\" \"", script.display()), ..quiet(Sort::App) };
    place.watching.record("one", shell.to_str().unwrap(), "RSTest Script", &plan, &place.root.join("kept")).unwrap();
    place.until_over("one");
    let (.., timeline) = place.watching.stop("one").unwrap();
    for search in ["action:createdFile target:RSTest_made.txt", "action:startedProcess target:RSTest_Sample.exe", "action:deletedFile target:RSTest_made.txt"] {
        is_new(&timeline, search);
    }
}

#[test]
fn a_script_runs_in_its_own_folder_and_is_compared() {
    let place = place_in(PathBuf::from(env!("CARGO_TARGET_TMPDIR")), "compared");
    let apps = place.root.join("Apps");
    fs::create_dir_all(&apps).unwrap();
    let setup = Setup { data: place.root.join("data"), windows: env::var("SystemRoot").unwrap(), folders: vec![files::Root { path: apps.to_string_lossy().into_owned(), depth: usize::MAX }], keys: vec![], only_tests: true };
    let recordings = Recordings::new(&setup);
    let script = place.root.join("RSTest_script.cmd");
    fs::write(&script, "@echo %~1> Apps\\RSTest_made.txt\r\n").unwrap();
    let plan = Plan { compares: true, words: "secret".into(), ..quiet(Sort::Script) };
    let recording = recordings.start_with("RSTest_Script", &plan).unwrap();
    assert_eq!((recording.is_watch, recording.plan.as_ref().map(|plan| plan.words.as_str())), (false, Some("")));
    place.watching.record(&recording.id, script.to_str().unwrap(), "RSTest Script", &plan, &recordings.timeline_folder(&recording.id).unwrap()).unwrap();
    place.until_over(&recording.id);
    let (activity, _, timeline) = place.watching.stop(&recording.id).unwrap();
    recordings.finish(&recording.id, Some(&activity), Some(&timeline)).unwrap();
    drop(timeline);
    assert_eq!(fs::read_to_string(apps.join("RSTest_made.txt")).unwrap().trim(), "secret");
    assert!(recordings.changes(&recording.id).unwrap().iter().any(|found| found.change.path.ends_with("RSTest_made.txt")));
}

#[test]
fn a_running_app_is_recorded_without_a_comparison() {
    let place = place("running");
    let recordings_at = Setup { data: place.root.join("data"), windows: env::var("SystemRoot").unwrap(), folders: vec![], keys: vec![], only_tests: true };
    let recordings = Recordings::new(&recordings_at);
    let mut app = Command::new(&place.program).arg("wait").spawn().unwrap();
    thread::sleep(Duration::from_millis(500));
    let plan = quiet(Sort::Game);
    let recording = recordings.start_with("RSTest_Running", &plan).unwrap();
    assert!(recording.is_watch);
    // Nothing was heard, so there is nothing to finish.
    assert!(recordings.finish(&recording.id, None, None).is_err());
    let joined = place.watching.record_running(&recording.id, &place.program, &plan, &recordings.timeline_folder(&recording.id).unwrap());
    let stopped = place.watching.stop(&recording.id);
    app.kill().unwrap();
    app.wait().unwrap();
    joined.unwrap();
    let (activity, _, timeline) = stopped.unwrap();
    let done = recordings.finish(&recording.id, Some(&activity), Some(&timeline)).unwrap();
    assert!(done.finished.is_some() && done.has_activity && recordings.changes(&recording.id).unwrap().is_empty());
}
