use residue_core::{
    activity::{Did, Expected, Place, Surroundings, Watch},
    events::{Event, Protocol, Source, parse},
};

/// Builds an event the way Windows lays it out.
#[derive(Default)]
struct Raw(Vec<u8>);
impl Raw {
    fn p(mut self, value: u64) -> Self { self.0.extend(value.to_le_bytes()); self }
    fn n(mut self, value: u32) -> Self { self.0.extend(value.to_le_bytes()); self }
    fn t(mut self, text: &str) -> Self { self.0.extend(text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes)); self }
    fn b(mut self, bytes: &[u8]) -> Self { self.0.extend(bytes); self }
}

fn samples() -> Vec<(Source, u16, u8, Vec<u8>, Event)> {
    let path = r"\Device\HarddiskVolume3\a.txt".to_owned();
    vec![
        (Source::File, 12, 0, Raw::default().p(1).p(2).p(77).n(0).n(0).n(0).t(&path).0, Event::FileOpened { object: 77, path: path.clone(), is_new: false }),
        (Source::File, 12, 1, Raw::default().p(1).p(77).n(2).n(0).n(0).n(0).t(&path).0, Event::FileOpened { object: 77, path: path.clone(), is_new: false }),
        (Source::File, 30, 1, Raw::default().p(1).p(77).n(2).n(0).n(0).n(0).t(&path).0, Event::FileOpened { object: 77, path: path.clone(), is_new: true }),
        (Source::File, 15, 0, Raw::default().p(9).p(1).p(2).p(77).p(5).n(4096).n(0).0, Event::FileRead { object: 77, bytes: 4096 }),
        (Source::File, 16, 1, Raw::default().p(9).p(1).p(77).p(5).n(2).n(512).n(0).n(0).0, Event::FileWritten { object: 77, bytes: 512 }),
        (Source::File, 26, 1, Raw::default().p(1).p(77).p(5).p(0).n(2).n(13).t(&path).0, Event::FileDeleted { path: path.clone() }),
        (Source::File, 27, 0, Raw::default().p(1).p(2).p(77).p(5).p(0).n(10).t(&path).0, Event::FileRenamed { object: 77, path }),
        (Source::Registry, 1, 0, Raw::default().p(3).p(4).n(0).n(1).t("").t("Fern").0, Event::KeyOpened { base_object: 3, object: 4, base: String::new(), name: "Fern".into(), is_new: true }),
        (Source::Registry, 5, 0, Raw::default().p(4).n(0).n(1).n(8).t("").t("Path").b(&[0, 0]).0, Event::ValueSet { object: 4, key: String::new(), value: "Path".into() }),
        (Source::Registry, 6, 0, Raw::default().p(4).n(0).t("").t("Path").0, Event::ValueDeleted { object: 4, key: String::new(), value: "Path".into() }),
        (Source::Process, 1, 1, Raw::default().n(20).p(0).n(10).n(1).n(0).t(r"\Device\HarddiskVolume3\b.exe").0, Event::Started { process: 20, parent: 10, image: r"\Device\HarddiskVolume3\b.exe".into() }),
        (Source::Process, 1, 4, Raw::default().n(20).p(0).p(0).n(10).p(0).n(1).n(0).n(0).n(0).b(&[1, 1, 0, 0, 0, 0, 0, 16]).n(8192).t(r"\Device\HarddiskVolume3\b.exe").n(0).0,
            Event::Started { process: 20, parent: 10, image: r"\Device\HarddiskVolume3\b.exe".into() }),
        (Source::Network, 10, 0, Raw::default().n(10).n(1500).b(&[203, 0, 113, 7, 10, 0, 0, 1]).b(&443u16.to_be_bytes()).b(&[0, 1]).0,
            Event::Traffic { process: 10, protocol: Protocol::Tcp, is_incoming: false, is_new: false, bytes: 1500, address: "203.0.113.7".parse().unwrap(), port: 443 }),
        (Source::Dns, 3008, 0, Raw::default().t("Fern.Example.").n(1).p(0).n(0).t("type:  5 x.example;::ffff:203.0.113.7;").0, Event::Resolved { name: "fern.example".into(), addresses: vec!["203.0.113.7".parse().unwrap()] }),
    ]
}

#[test]
fn every_event_is_read_and_short_ones_are_refused() {
    for (source, id, version, data, expected) in samples() {
        assert_eq!(parse(source, id, version, &data), Some(expected), "{source:?} {id} v{version}");
        for end in 0..data.len() {
            let _ = parse(source, id, version, &data[..end]);
        }
        assert_eq!(parse(source, id, version, &data[..3.min(data.len())]), None);
    }
    assert_eq!(parse(Source::File, 999, 1, &[0; 100]), None);
    assert_eq!(parse(Source::Registry, 5, 0, &Raw::default().p(4).n(0xC000_0022).n(1).n(8).t("").t("Path").0), None, "what Windows refused did not happen");
}

fn watch() -> Watch {
    let around = Surroundings {
        drives: vec![(r"\Device\HarddiskVolume3".into(), "C:".into()), (r"\Device\HarddiskVolume30".into(), "D:".into())],
        windows: r"C:\Windows".into(), profile: r"C:\Users\Sam".into(), person: "S-1-5-21-1".into(), app_folder: r"C:\Program Files\Fern".into(), app_name: "Fern".into(),
    };
    Watch::new(around, [10])
}

fn open(object: u64, path: &str) -> Event {
    Event::FileOpened { object, path: format!(r"\Device\HarddiskVolume3{path}"), is_new: false }
}

#[test]
fn reads_and_writes_find_their_file_and_its_place() {
    let mut watch = watch();
    for (object, path) in [(1, r"\Program Files\Fern\a.dll"), (2, r"\Users\Sam\Documents\letter.txt"), (3, r"\Windows\System32\x.dll"), (4, r"\Users\Sam\AppData\Local\Temp\t"), (5, r"\Users\Sam\AppData\Roaming\Other\b"), (6, r"\Users\Sam\AppData\Roaming\Fern\c")] {
        watch.see(10, 0, open(object, path));
        watch.see(10, 1, Event::FileRead { object, bytes: 10 });
    }
    watch.see(10, 2, Event::FileWritten { object: 2, bytes: 5 });
    watch.see(10, 2, Event::FileWritten { object: 2, bytes: 5 });
    watch.see(10, 2, Event::FileRead { object: 99, bytes: 7 });
    let now = watch.so_far(3, 2);
    let place = |path: &str| now.files.iter().find(|file| file.path == path).unwrap().place.unwrap();
    assert_eq!(place(r"C:\Program Files\Fern\a.dll"), Place::Own);
    assert_eq!(place(r"C:\Users\Sam\AppData\Roaming\Fern\c"), Place::Own);
    assert_eq!(place(r"C:\Windows\System32\x.dll"), Place::Windows);
    assert_eq!(place(r"C:\Users\Sam\AppData\Local\Temp\t"), Place::Temporary);
    assert_eq!(place(r"C:\Users\Sam\AppData\Roaming\Other\b"), Place::Other);
    assert_eq!((now.files[0].path.as_str(), now.files[0].read, now.files[0].written, now.files[0].place), (r"C:\Users\Sam\Documents\letter.txt", 10, 10, Some(Place::Personal)));
    assert_eq!((now.unnamed, now.lost), (7, 2), "what is not known is said");
    assert_eq!(now.lines.iter().filter(|line| line.what == Did::WroteFile).count(), 1, "the same thing is said once");
}

#[test]
fn programs_it_starts_are_followed_and_others_are_not() {
    let mut watch = watch();
    let started = |process, parent| Event::Started { process, parent, image: r"\Device\HarddiskVolume3\child.exe".into() };
    watch.see(4, 0, started(20, 10));
    watch.see(4, 0, started(21, 20));
    watch.see(4, 0, started(30, 5));
    assert!(watch.follows(21) && !watch.follows(30));
    watch.see(30, 1, open(1, r"\secret.txt"));
    watch.see(30, 1, Event::FileRead { object: 1, bytes: 9 });
    assert!(watch.so_far(1, 0).files.is_empty());
    watch.see(4, 2, Event::Stopped { process: 20 });
    // The number 20 is used again by a stranger.
    watch.see(4, 3, started(20, 5));
    assert!(!watch.follows(20));
    assert_eq!(watch.so_far(3, 0).programs, [r"C:\child.exe"]);
    for process in [10, 21] {
        watch.see(4, 4, Event::Stopped { process });
    }
    assert!(watch.is_over());
}

#[test]
fn registry_paths_are_put_together() {
    let mut watch = watch();
    let key = |base_object, object, base: &str, name: &str| Event::KeyOpened { base_object, object, base: base.into(), name: name.into(), is_new: false };
    watch.see(10, 0, key(0, 1, "", r"\REGISTRY\USER\S-1-5-21-1\Software"));
    watch.see(10, 0, key(1, 2, "", "Fern"));
    watch.see(10, 0, key(0, 3, r"\REGISTRY\MACHINE", "SOFTWARE\\Fern"));
    watch.see(10, 0, key(0, 4, "", r"\REGISTRY\USER\S-1-5-21-1_Classes\.fern"));
    for object in [2, 3, 4] {
        watch.see(10, 1, Event::ValueSet { object, key: String::new(), value: "x".into() });
    }
    watch.see(10, 1, Event::ValueSet { object: 2, key: String::new(), value: String::new() });
    watch.see(10, 1, Event::ValueRead { object: 1, key: String::new(), value: "y".into() });
    let now = watch.so_far(1, 0);
    let paths: Vec<_> = now.keys.iter().filter(|key| !key.changed.is_empty()).map(|key| key.path.as_str()).collect();
    assert_eq!(paths.len(), 3);
    for path in [r"HKCU\Software\Fern", r"HKLM\SOFTWARE\Fern", r"HKCU\Software\Classes\.fern"] {
        assert!(paths.contains(&path), "{path} in {paths:?}");
    }
    assert_eq!(now.keys.iter().find(|key| key.path == r"HKCU\Software\Fern").unwrap().changed, ["(Default)", "x"]);
}

#[test]
fn addresses_get_the_name_that_was_looked_up() {
    let mut watch = watch();
    let send = |process, bytes, is_incoming, address: &str| Event::Traffic { process, protocol: Protocol::Tcp, is_incoming, is_new: false, bytes, address: address.parse().unwrap(), port: 443 };
    watch.see(999, 0, Event::Resolved { name: "fern.example".into(), addresses: vec!["203.0.113.7".parse().unwrap()] });
    watch.see(0, 1, send(10, 100, false, "203.0.113.7"));
    watch.see(0, 1, send(10, 900, true, "203.0.113.7"));
    watch.see(0, 1, send(10, 5, false, "198.51.100.1"));
    watch.see(0, 1, send(11, 5, false, "198.51.100.2"));
    let now = watch.so_far(1, 0);
    assert_eq!(now.contacts.len(), 2);
    assert_eq!((now.contacts[0].host.as_deref(), now.contacts[0].sent, now.contacts[0].received), (Some("fern.example"), 100, 900));
    assert_eq!((now.contacts[1].host.as_deref(), now.contacts[1].address.as_str()), (None, "198.51.100.1"));
}

#[test]
fn a_program_that_was_let_in_stays_when_windows_tells_of_it_later() {
    let start = |process, parent, name: &str| Event::Started { process, parent, image: format!(r"\Device\HarddiskVolume3\x\{name}") };
    let mut watch = Watch::for_install(Surroundings::default(), Expected { parent: 5, name: "cmd.exe".into(), helpers: vec![] });
    watch.follow(22, "Cmd.exe");
    watch.see(0, 0, start(22, 5, "cmd.exe"));
    assert!(watch.is_own(22) && !watch.is_over(), "it has only just begun");
    watch.see(0, 1, start(23, 22, "curl.exe"));
    watch.follow(23, "curl.exe");
    watch.see(0, 2, Event::Stopped { process: 22 });
    assert!(watch.is_own(23) && !watch.is_over());
    watch.see(0, 3, Event::Stopped { process: 23 });
    assert!(watch.is_over());
    // The same numbers, but other programs by now.
    watch.see(0, 4, start(22, 7, "cmd.exe"));
    watch.see(0, 4, start(23, 7, "curl.exe"));
    assert!(!watch.follows(22) && !watch.follows(23));
    watch.follow(24, "a.exe");
    watch.see(0, 5, start(24, 7, "b.exe"));
    assert!(!watch.follows(24), "another program got the number");
}

#[test]
fn an_installer_is_followed_from_its_first_moment_with_the_windows_installer() {
    let start = |process, parent, name: &str| Event::Started { process, parent, image: format!(r"\Device\HarddiskVolume3\x\{name}") };
    let mut watch = Watch::for_install(Surroundings { drives: vec![(r"\Device\HarddiskVolume3".into(), "C:".into())], ..Surroundings::default() }, Expected { parent: 5, name: "Setup.exe".into(), helpers: vec![60] });
    assert!(!watch.is_over(), "it has not even begun");
    watch.see(0, 0, start(20, 5, "browser.exe"));
    watch.see(0, 0, start(21, 6, "setup.exe"));
    assert!(!watch.follows(20) && !watch.follows(21), "another child of ours, and the same name from somebody else");
    watch.see(0, 0, start(22, 5, "setup.exe"));
    watch.see(0, 1, start(23, 22, "part.exe"));
    watch.see(0, 1, start(61, 7, "msiexec.exe"));
    watch.see(0, 1, start(62, 61, "helper.exe"));
    assert!([22, 23, 60, 61, 62].into_iter().all(|process| watch.follows(process)));
    watch.see(61, 2, Event::FileOpened { object: 1, path: r"\Device\HarddiskVolume3\Apps\new.dll".into(), is_new: true });
    watch.see(0, 3, Event::Stopped { process: 22 });
    assert!(!watch.is_over());
    watch.see(0, 3, Event::Stopped { process: 23 });
    assert!(watch.is_over(), "the Windows Installer stays for minutes");
    assert!(watch.so_far(3, 0).files.iter().any(|file| file.is_new && file.path == r"C:\Apps\new.dll"));
    let mut plain = Watch::new(Surroundings::default(), [22]);
    plain.see(0, 0, start(61, 7, "msiexec.exe"));
    assert!(!plain.follows(61), "only installers have to do with it");
}

#[test]
fn nothing_is_cut_off() {
    let mut watch = watch();
    for number in 0..20_000u64 {
        watch.see(10, 0, Event::FileOpened { object: number, path: format!(r"\Device\HarddiskVolume3\many\{number}"), is_new: true });
    }
    let now = watch.so_far(1, 0);
    assert_eq!((now.files.len(), now.lines.len(), now.lost), (20_000, 20_000, 0));
}
