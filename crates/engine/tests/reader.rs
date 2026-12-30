//! The isolated reader with files that try to break it.

use std::{env, fs, net::TcpListener, path::{Path, PathBuf}, time::Duration};

use residue_analyze::code::Wanted;
use residue_engine::reader::Reader;

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("RSTest_Reader_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, bytes).unwrap();
        path
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn rules(text: &str) -> Vec<(String, String)> {
    vec![("mine.yar".into(), text.into()), ("broken.yar".into(), "rule x { condition: nothing }".into())]
}

const RULE: &str = r#"rule Marked : T1027 { meta: description = "A mark" severity = "high" triage_family = "RSTest_Kin" triage_tags = "stealer, loader" attack = "t1059.001" strings: $a = "RSTest_Mark" wide ascii condition: $a }
import "pe"
rule Program { condition: pe.is_pe }"#;

#[test]
fn reads_and_compares_files() {
    let place = Place::new("reads");
    let marked = place.file("a.txt", b"hello RSTest_Mark there");
    let own = env::current_exe().unwrap();
    let reader = Reader::new().unwrap_or_else(|error| panic!("{error} {own:?}"));
    let checked = reader.check(&rules(RULE)).unwrap();
    assert_eq!((checked.found.len(), checked.problems.len(), checked.problems[0].0.as_str()), (2, 1, "broken.yar"), "{checked:?}");
    let missing = place.0.join("missing");
    let looked = reader.look(&[&marked, &own, &missing], &rules(RULE));
    assert_eq!(looked[0].problems, [""; 0]);
    let found = &looked[0].matches[0];
    assert_eq!((found.rule.name.as_str(), found.rule.level.as_str(), found.rule.description.as_str(), found.places[0].clone()), ("Marked", "high", "A mark", ("$a".into(), 6, "RSTest_Mark".into())));
    assert_eq!(found.rule.techniques, ["T1027", "T1059.001"]);
    assert_eq!((found.rule.family.as_str(), found.rule.labels.join(" ")), ("RSTest_Kin", "stealer loader".to_owned()));
    assert!(looked[1].matches.iter().any(|found| found.rule.name == "Program"), "{:?}", looked[1].problems);
    assert!(!looked[2].problems.is_empty());
    let report = reader.report(&own, &[], &rules(RULE)).unwrap();
    assert!(report.matches.iter().any(|found| found.rule.name == "Program") && report.report.unwrap().kind.contains("64-bit"));
    assert!(reader.report(&missing, &[], &[]).is_err());
}

/// A ZIP that needs a password.
fn locked(place: &Place, name: &str, password: &str) -> PathBuf {
    let path = place.0.join(name);
    let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    zip.start_file("RSTest_inner.txt", zip::write::SimpleFileOptions::default().with_aes_encryption(zip::AesMode::Aes256, password)).unwrap();
    std::io::Write::write_all(&mut zip, b"hello RSTest_Mark, pay to 1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa").unwrap();
    zip.finish().unwrap();
    path
}

#[test]
fn locked_archives_open_with_their_password() {
    let place = Place::new("locked");
    let reader = Reader::new().unwrap();
    let inner = |path: &Path| reader.report(path, &[], &[]).unwrap().report.unwrap().contents.into_iter().next().unwrap();
    // The usual one is tried without asking.
    let usual = locked(&place, "usual.zip", "infected");
    assert_eq!((inner(&usual).gap, inner(&usual).size > 0), (None, true));
    let own = locked(&place, "own.zip", "pine cone 7");
    assert_eq!(inner(&own).gap.as_deref(), Some("Needs a password"));
    residue_engine::reader::unlock(&own, "wrong");
    assert_eq!(inner(&own).gap.as_deref(), Some("Needs a password"));
    residue_engine::reader::unlock(&own, "pine cone 7");
    assert_eq!(inner(&own).gap, None);
    let report = reader.report(&own, &[], &[]).unwrap().report.unwrap();
    assert!(report.clues.iter().any(|clue| clue.value == "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"), "{:?}", report.clues);
    // And the file in it opens by itself.
    assert!(reader.report(&own, &[0], &[]).unwrap().report.unwrap().size > 0);
}

#[test]
fn clues_say_where_they_were() {
    use residue_analyze::ClueKind;
    use residue_engine::{clues::gather, sandboxed::Run};
    let place = Place::new("clues");
    let (one, two) = (place.file("0.bin", b"send 0.1 to 1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa and ask https://RSTest.example/gate?key=77 or https://other.example/x"), place.file("1.bin", b"to 1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"));
    let run: Run = serde_json::from_str(r#"{"requests":[{"time":5,"protocol":"http","host":"rstest.example","address":"192.0.2.9","port":80,"method":"GET","url":"","agent":"","status":200,"sent":1,"received":2,"note":""}]}"#).unwrap();
    let (found, gaps) = gather(&[("a.exe".into(), one), (r"C:\RSTest\b.dll".into(), two), ("gone".into(), place.0.join("gone"))], &run, None);
    let of = |kind: ClueKind| found.iter().filter(|trace| trace.kind == kind).collect::<Vec<_>>();
    assert_eq!(of(ClueKind::Wallet)[0].from, ["a.exe", r"C:\RSTest\b.dll"]);
    let servers = of(ClueKind::Server);
    assert!(servers.len() == 1 && servers[0].value.to_lowercase().contains("rstest.example/gate") && !servers[0].value.contains("77"), "only what was really asked: {servers:?}");
    assert_eq!(gaps, ["1 file was not searched for clues"]);
}

/// The same questions for a file, and for a file in a file in a file.
#[test]
fn files_inside_are_like_files() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let place = Place::new("inside");
    let pack = |name: &str, bytes: &[u8]| {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut writer, bytes).unwrap();
        writer.finish().unwrap().into_inner()
    };
    let library = fs::read(r"C:\Windows\System32\version.dll").unwrap();
    let (plain, packed) = (place.file("version.dll", &library), place.file("a.zip", &pack("b.zip", &pack("version.dll", &library))));
    let reader = Reader::new().unwrap();
    let whole = reader.report(&packed, &[], &rules(RULE)).unwrap();
    let entry = whole.report.as_ref().unwrap().contents.iter().find(|entry| entry.name == "version.dll").unwrap();
    assert_eq!(whole.matches.iter().map(|found| (found.rule.name.as_str(), found.inside.as_str())).collect::<Vec<_>>(), [("Program", "version.dll")]);
    let (one, other) = (reader.report(&plain, &[], &[]).unwrap().report.unwrap(), reader.report(&packed, &entry.at, &[]).unwrap().report.unwrap());
    assert_eq!((one.sha256 == entry.sha256, &one), (true, &other));
    let code = reader.functions(&packed, &entry.at).unwrap();
    assert_eq!(reader.functions(&plain, &[]).unwrap(), code);
    let wanted = vec![Wanted { start: code.functions[0].address, skip: 0, count: 5 }];
    let first = reader.part(&plain, &[], wanted.clone()).unwrap();
    assert_eq!((first[0].is_empty(), &first), (false, &reader.part(&packed, &entry.at, wanted).unwrap()));
    assert_eq!(reader.texts(&plain, &[]).unwrap(), reader.texts(&packed, &entry.at).unwrap());
    let (part, all) = reader.bytes(&packed, &entry.at, 16).unwrap();
    assert_eq!((STANDARD.decode(part).unwrap().as_slice(), all), (&library[16..], library.len() as u64));
    let mut copy = Vec::new();
    reader.copy(&packed, &entry.at, &mut copy).unwrap();
    assert!(copy == library, "{} of {}", copy.len(), library.len());
    assert!(reader.copy(&packed, &[7], &mut copy).is_err());
    let find = |from, text| reader.find(&packed, &entry.at, from, text).unwrap();
    assert_eq!((find(0, "4d 5a"), find(0, "MZ"), find(library.len() as u64, "MZ"), find(0, "no such text")), (Some(0), Some(0), None, None));
    assert!(find(0, "FileDescription").is_some_and(|at| library[at as usize..].starts_with(b"F\0i\0l\0")));
    let alike = reader.alike(&packed, &entry.at, &plain).unwrap();
    assert_eq!(alike.share, 100);
    let text = place.file("a.ps1", "one\r\n\ttwo\u{1}\nthree".as_bytes());
    assert_eq!(reader.lines(&text, &[]).unwrap(), (vec!["one".into(), "\ttwo·".into(), "three".into()], true));
    assert_eq!(reader.lines(&place.file("empty.txt", b""), &[]).unwrap().0, [""; 0]);
    assert!(reader.report(&packed, &[7], &[]).is_err());
}

#[test]
fn a_file_that_ends_it_does_not_take_the_others_along() {
    let place = Place::new("bomb");
    let files = [place.file("a.txt", b"RSTest_Mark"), place.file("big.bin", &vec![0; 90 << 20]), place.file("b.txt", b"RSTest_Mark")];
    let mut reader = Reader::new().unwrap();
    // This rule looks at every byte on its own.
    let slow = format!("{RULE}\nrule Slow {{ condition: for all i in (0..filesize - 1) : (uint8(i) < 200) }}");
    reader.limits.time = Duration::from_secs(1);
    let looked = reader.look(&files.iter().map(PathBuf::as_path).collect::<Vec<_>>(), &rules(&slow));
    assert_eq!((looked[0].matches.len(), looked[2].matches.len()), (2, 2), "{looked:?}");
    assert!(looked[1].problems[0].contains("too long"), "{looked:?}");
    // It unpacks to more than there is.
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut packed, &vec![0; 200 << 20]).unwrap();
    let bomb = place.file("bomb.gz", &packed.finish().unwrap());
    reader.limits.memory = 64 << 20;
    let report = reader.report(&bomb, &[], &[]).unwrap().report.unwrap();
    assert!(report.contents[0].gap.as_ref().is_some_and(|gap| gap.contains("memory")), "{report:?}");
    // This one is stopped from outside.
    let texts = place.file("texts.bin", &b"many texts\0".repeat(4 << 20));
    let error = reader.texts(&texts, &[]).unwrap_err().to_string();
    assert!(error.contains("memory"), "{error}");
    reader.limits.memory = 1 << 30;
    reader.limits.time = Duration::from_millis(1);
    let looked = reader.look(&[&files[0]], &rules(RULE));
    assert!(looked[0].problems[0].contains("too long"), "{looked:?}");
}

/// The sample tries everything that a taken-over reader would try.
#[test]
fn it_can_do_nothing_else() {
    let place = Place::new("cage");
    let sample = env::current_exe().unwrap().ancestors().map(|folder| folder.join("RSTest_Caged.exe")).find(|file| file.is_file()).expect("build everything first");
    let program = place.0.join("RSTest_Caged.exe");
    fs::copy(sample, &program).unwrap();
    let secret = place.file("secret.txt", b"secret");
    let given = place.file("given.txt", b"given");
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let task = format!("{}\n{}\n{}", secret.display(), place.0.join("new.txt").display(), server.local_addr().unwrap());
    let mut said = Vec::new();
    let limits = residue_platform::cage::Limits { memory: 256 << 20, time: Duration::from_secs(20), output: 1 << 20 };
    residue_platform::cage::run(&program, &[fs::File::open(&given).unwrap()], task.as_bytes(), limits, |line| said.push(line.to_owned())).unwrap();
    assert_eq!(said, ["given: given", "read: no", "write: no", "connect: no", "start: no", "registry: no"]);
    assert!(!Path::new(&place.0.join("new.txt")).exists());
}

/// Rules about files are used on what an app has written, and it stays with the recording.
#[test]
fn written_files_are_compared() {
    use residue_core::steps::{Action, Origin, Step};
    use residue_engine::{Setup, rulebook::Rulebook, timeline::{New, Timeline}};
    let place = Place::new("written");
    let setup = Setup { data: place.0.join("data"), windows: env::var("SystemRoot").unwrap(), folders: vec![], keys: vec![], only_tests: true };
    let rules = Rulebook::new(&setup);
    assert!(rules.now().unwrap().yara.is_empty());
    fs::create_dir_all(&rules.folder).unwrap();
    for (name, text) in self::rules(RULE) {
        fs::write(rules.folder.join(name), text).unwrap();
    }
    let entries = { rules.reload().unwrap(); rules.list().unwrap() };
    let of = |name: &str| entries.iter().find(|entry| entry.file == name).unwrap();
    assert!(of("mine.yar").problem.is_none() && of("mine.yar").description == "Marked, Program" && of("broken.yar").problem.is_some(), "{:?}", of("broken.yar"));
    let folder = setup.data.join("recordings").join("1-0").join("timeline");
    let timeline = Timeline::create(&folder, false).unwrap();
    let files = [place.file("one.txt", b"RSTest_Mark"), place.file("two.txt", b"nothing"), place.0.join("gone.txt")];
    timeline.write(|add| files.iter().for_each(|file| add(New { time: 1, process: 0, thread: 1, origin: Origin::App, step: Step::new(Action::WroteFile, file.to_string_lossy()), call: None }))).unwrap();
    timeline.save(u64::MAX).unwrap();
    rules.look_at_files(&timeline);
    timeline.finish().unwrap();
    drop(timeline);
    let again = Timeline::open(&folder).unwrap();
    let found = again.findings(&rules.now().unwrap().book).unwrap();
    let marked = found.findings.iter().find(|finding| finding.id == "yara:Marked").unwrap();
    assert_eq!((marked.targets.as_slice(), found.score, marked.family.as_str()), ([files[0].to_string_lossy().into_owned()].as_slice(), 10, "RSTest_Kin"), "a rule that names a family is certain: {found:?}");
    assert_eq!(again.indexes(&residue_engine::lists::Query { search: marked.search.clone(), ..Default::default() }).unwrap(), [0]);
    rules.set(&["mine.yar".into()], false).unwrap();
    assert!(rules.now().unwrap().yara.is_empty() && Rulebook::new(&setup).list().unwrap().iter().any(|entry| entry.id == "mine.yar" && !entry.is_on));
}
