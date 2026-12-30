//! The probe in the sample program of this project. Nothing else is ever touched.

use std::{env, fs, path::PathBuf, process::Command, time::{Duration, Instant}};

use residue_platform::probe::{Probe, Probes, Refusal, Sleeping};
use residue_wire::{LOADED, SPECS};

/// Its own folder with its own copy of the sample.
struct Place(PathBuf);

impl Place {
    fn new(name: &str, sample: &str) -> Self {
        let folder = env::temp_dir().join(format!("RSTest_Probe_{name}_{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        fs::copy(target().join(sample), folder.join("RSTest_sample.exe")).expect("build residue-sample first");
        Self(folder)
    }
    fn program(&self) -> String {
        self.0.join("RSTest_sample.exe").to_string_lossy().into_owned()
    }
    fn folder(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn target() -> PathBuf {
    env::current_exe().unwrap().ancestors().find(|folder| folder.join("RSTest_Sample.exe").is_file()).expect("build residue-sample first").to_owned()
}

fn probes() -> Probes {
    Probes::in_folder(&target())
}

/// Reads until the app has ended. Children are answered, but not followed.
fn follow(probe: &mut Probe, mut each: impl FnMut(&str, &residue_core::record::Call)) -> u32 {
    let start = Instant::now();
    loop {
        probe.beat();
        for (ask, process) in probe.asks() {
            probe.answer(ask, process);
        }
        let exit = probe.exit();
        let read = probe.read(usize::MAX, |call| each(if call.spec == LOADED { "loaded" } else { SPECS[usize::from(call.spec)].name }, call));
        if let Some(code) = exit.filter(|_| read == 0) {
            return code;
        }
        assert!(start.elapsed() < Duration::from_secs(40), "the sample hangs");
        std::thread::sleep(Duration::from_millis(2));
    }
}

const BIG: &str = "RSTest_Sample.exe";
const SMALL: &str = "RSTest_Sample32.exe";

#[test]
fn sees_every_call_from_the_first_on() {
    every_call(Place::new("calls", BIG));
}

#[test]
fn sees_every_call_of_a_32_bit_app() {
    every_call(Place::new("calls32", SMALL));
}

fn every_call(place: Place) {
    let sleeping = Sleeping::new(&place.program(), &format!("calls \"{}\"", place.folder())).unwrap();
    let mut probe = Probe::before_start(sleeping.id, &probes()).unwrap();
    sleeping.wake();
    let mut seen: Vec<(String, Vec<String>, usize)> = Vec::new();
    let mut raw = Vec::new();
    let code = follow(&mut probe, |name, call| {
        raw.extend(call.names.iter().flat_map(|name| name.bytes.to_vec()));
        let names = call.names.iter().map(|text| if name == "getaddrinfo" { text.ansi() } else { text.wide() }).collect();
        seen.push((name.to_owned(), names, call.frames.len()));
    });
    assert_eq!(code, 0, "the sample must work as always");
    assert_eq!(probe.lost(), 0);
    let has = |name: &str, text: &str| seen.iter().any(|(call, names, _)| call == name && (text.is_empty() || names.iter().any(|name| name.to_lowercase().contains(&text.to_lowercase()))));
    for (name, text) in [
        ("loaded", "kernel32.dll"), ("NtCreateFile", "RSTest_first.txt"), ("NtCreateFile", "RSTest_notes.txt"), ("NtSetInformationFile", "RSTest_moved.txt"), ("NtWriteFile", ""), ("NtReadFile", ""), ("NtClose", ""),
        ("NtCreateKey", "RSTest_Calls"), ("NtSetValueKey", "RSTest_Value"), ("NtDeleteValueKey", "RSTest_Value"), ("NtDeleteKey", ""), ("NtCreateUserProcess", "RSTest_sample.exe"), ("NtProtectVirtualMemory", ""), ("NtAllocateVirtualMemory", ""),
        ("NtWriteVirtualMemory", ""), ("NtTerminateProcess", ""), ("GetAddrInfoW", "localhost"), ("NtUserOpenClipboard", ""), ("NtUserGetClipboardData", ""), ("NtGdiBitBlt", ""), ("NtUserSetWindowsHookEx", ""),
        ("BCryptOpenAlgorithmProvider", "AES"), ("CryptProtectData", ""), ("CoCreateInstance", ""), ("OpenServiceW", "RSTest_NoSuchService"),
    ] {
        assert!(has(name, text), "{name} {text} was not seen. Unwatched: {:?}", probe.unwatched());
    }
    let first = seen.iter().position(|(_, names, _)| names.iter().any(|name| name.contains("RSTest_first.txt"))).unwrap();
    let main = seen.iter().position(|(_, names, _)| names.iter().any(|name| name.contains("RSTest_notes.txt"))).unwrap();
    assert!(first < main);
    assert!(seen.iter().filter(|(name, ..)| name == "NtCreateFile").all(|(.., frames)| *frames >= 3), "every call says where it came from");
    assert!(!String::from_utf16_lossy(&raw.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>()).contains("secret_content"), "contents stay where they are");
    assert_eq!(probe.unwatched(), Vec::<&str>::new(), "every call of a loaded library can be watched on this version of Windows");
}

#[test]
fn joins_a_running_app_and_leaves_it_alone_afterwards() {
    join(Place::new("join", BIG));
}

#[test]
fn joins_a_running_32_bit_app() {
    join(Place::new("join32", SMALL));
}

fn join(place: Place) {
    let mut child = Command::new(place.program()).args(["busy", &place.folder()]).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let mut probe = Probe::join(child.id(), &probes()).unwrap();
    assert!(probe.is_ready() && probe.watched() > 30);
    let mut names = Vec::new();
    let code = follow(&mut probe, |name, call| names.push((name.to_owned(), call.names.first().map(|name| name.wide()).unwrap_or_default())));
    assert_eq!((code, child.wait().unwrap().code()), (0, Some(0)));
    assert!(names.iter().any(|(name, text)| name == "NtCreateFile" && text.contains("RSTest_notes.txt")));
    assert!(names.iter().any(|(name, _)| name == "NtDeviceIoControlFile"));
}

#[test]
fn an_app_goes_on_when_nobody_listens_any_more() {
    let place = Place::new("alone", BIG);
    let sleeping = Sleeping::new(&place.program(), &format!("calls \"{}\"", place.folder())).unwrap();
    let id = sleeping.id;
    let probe = Probe::before_start(id, &probes()).unwrap();
    sleeping.wake();
    // Nobody reads and nobody answers, as after a crash of Residue. The memory goes away with us, but not for the app.
    let watch = residue_platform::processes::path_of(id);
    assert!(watch.is_some());
    let start = Instant::now();
    while probe.exit().is_none() {
        assert!(start.elapsed() < Duration::from_secs(30), "it waits for us forever");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(probe.exit(), Some(0));
}

#[test]
fn leaves_protected_processes_alone() {
    // The system process. Only asked, never touched.
    assert!(matches!(Probe::join(4, &probes()).err(), Some(Refusal::IsProtected | Refusal::HasEnded | Refusal::NeedsRights)));
}
