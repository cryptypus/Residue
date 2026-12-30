//! Asking all recordings, comparing two of them, going back to a moment, and reports.

use std::{collections::HashMap, env, fs, path::PathBuf, sync::Arc};

use residue_core::{activity::{Activity, Contact, FileUse}, steps::{Action, Origin, Step}};
use residue_engine::{Setup, asking::{Answer, ask}, comparing::{Whose, compare}, lists::{Kept, List, Query}, recording::{Recordings, Sandboxed}, report::Dossier, rulebook::Rulebook, timeline::{Depth, New, Participant, Timeline}};
use serde_json::Value;

struct Place {
    folder: PathBuf,
    setup: Setup,
}

impl Place {
    fn new(name: &str) -> Self {
        let folder = env::temp_dir().join(format!("RSTest_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self { setup: Setup { data: folder.join("data"), windows: r"C:\Windows".into(), folders: vec![], keys: vec![], only_tests: true }, folder }
    }

    /// A program with this number of files, which are written by a second process.
    fn watched(&self, name: &str, files: u64, extra: &[Step]) -> String {
        let timeline = Timeline::create(&self.folder.join(format!("watch {files} {}", extra.len())), true).unwrap();
        self.fill(&timeline, files, extra);
        let profile = env::var("USERPROFILE").unwrap();
        let activity = Activity {
            seconds: 9,
            files: vec![FileUse { path: format!(r"{profile}\RSTest <b>gone</b>.dll"), place: None, read: 0, written: 5, is_new: true, is_deleted: false }],
            contacts: vec![Contact { host: Some("rstest.example".into()), address: "192.0.2.7".into(), port: 443, protocol: "TCP".into(), sent: 10, received: 20 }],
            ..Activity::default()
        };
        Recordings::new(&self.setup).keep_watch(name, &activity, &timeline).unwrap().id
    }

    fn fill(&self, timeline: &Timeline, files: u64, extra: &[Step]) {
        let app = |id, parent, name: &str| Participant { id, parent, name: name.into(), path: format!(r"C:\RSTest\{name}"), depth: Depth::Whole, unwatched: vec![], exit: None, via: None };
        let (setup, helper) = (timeline.join(app(files as u32 * 10 + 1, 4, if files == 6 { "setup-2.exe" } else { "setup.exe" })).unwrap(), timeline.join(app(files as u32 * 10 + 2, files as u32 * 10 + 1, "helper.exe")).unwrap());
        timeline.write(|add| {
            let mut say = |time: u64, process, step| add(New { time: time * 10_000, process, thread: 1, origin: Origin::App, step, call: None });
            say(0, setup, Step { amount: files * 10 + 2, note: r#""C:\RSTest\helper.exe" /all"#.into(), ..Step::new(Action::StartedProcess, r"C:\RSTest\helper.exe") });
            for number in 0..files {
                say(1000 + number, helper, Step { amount: 100, ..Step::new(Action::WroteFile, format!(r"C:\RSTest\{}\{number}.dll", if number % 2 == 0 { "even" } else { "odd" })) });
            }
            say(5000, helper, Step::new(Action::Ended, ""));
            extra.iter().for_each(|step| say(8000, setup, step.clone()));
            say(9000, setup, Step { amount: 7, ..Step::new(Action::Sent, "192.0.2.7:443") });
        }).unwrap();
        timeline.save(u64::MAX).unwrap();
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn run_key(user: &str) -> Step {
    Step { note: "RSTest".into(), ..Step::new(Action::SetValue, format!(r"HKU\S-1-5-21-1-2-{user}-1001\Software\Microsoft\Windows\CurrentVersion\Run")) }
}

#[test]
fn all_recordings_can_be_asked() {
    let place = Place::new("Asking");
    let (one, _two) = (place.watched("One", 10, &[]), place.watched("Two", 5, &[]));
    let recordings = Recordings::new(&place.setup);
    recordings.from_places("No timeline", &[], true).unwrap();
    recordings.describe(&one, "", &["old".into(), " OLD ".into(), "a, b".into()], " first ").unwrap();
    let recording = recordings.get(&one).unwrap();
    assert_eq!((recording.name.as_str(), recording.tags.as_slice(), recording.note.as_str(), recording.is_watch), ("One", ["old".to_owned(), "a  b".to_owned()].as_slice(), "first", true));

    let rules = Rulebook::new(&place.setup).now().unwrap();
    let bundles = |question: &str| match ask(&place.setup, &rules.book, question).unwrap() { (asked, Answer::Bundles(all)) => (asked, all), _ => panic!("{question}") };
    let (asked, found) = bundles("process:helper.exe action:write path:*.dll | group by folder");
    let short: Vec<_> = found.iter().map(|one| (one.name.as_str(), one.steps, one.targets, one.size, one.recordings.len())).collect();
    assert_eq!(short, [(r"C:\RSTest\even", 8, 5, 800, 2), (r"C:\RSTest\odd", 7, 5, 700, 2)]);
    assert_eq!((asked.steps, asked.searched, asked.fitting, asked.skipped), (15, 2, 2, 1));
    let names = |question| bundles(question).1.into_iter().map(|one| (one.name, one.steps)).collect::<Vec<_>>();
    assert_eq!(names("path:*.dll tag:old | group by type"), [("dll".to_owned(), 10)]);
    assert_eq!(names("path:*.dll -tag:old | group by recording"), [("Two".to_owned(), 5)]);
    assert_eq!(names("recording:tw* | group by host | top 3"), [("192.0.2.7".to_owned(), 1)]);
    assert_eq!(names("| group by process | top 1"), [("helper.exe".to_owned(), 17)]);
    let (asked, Answer::Hits(hits)) = ask(&place.setup, &rules.book, "action:sent").unwrap() else { panic!() };
    assert_eq!((asked.steps, hits.len(), hits[0].time, hits[0].size, hits[0].target.as_str()), (2, 2, 9_000_000, 7, "192.0.2.7:443"));
    // The place leads back to the same step.
    let hit = hits.iter().find(|hit| hit.recording == one).unwrap();
    assert_eq!(recordings.timeline(&one).unwrap().detail(hit.step).unwrap().target, "192.0.2.7:443");
    assert!(ask(&place.setup, &rules.book, "a | group by moon").is_err());
    assert_eq!(Kept::Hits(hits).page(List::Hits, &Query { search: "kind:network".into(), ..Query::default() }).unwrap().fitting, 2);
}

#[test]
fn two_recordings_can_be_compared() {
    let place = Place::new("Comparing");
    let left = place.watched("Left", 4, &[run_key("3")]);
    // The next version, so the program has another name.
    let right = place.watched("Right", 6, &[run_key("4"), Step::new(Action::CreatedFile, r"C:\Users\Sam\AppData\Local\Temp\is-AB12C.tmp\x.dll")]);
    let rules = Rulebook::new(&place.setup).now().unwrap();
    let (balance, rows) = compare(&place.setup, &rules.book, &left, &right).unwrap();
    let find = |action, end: &str| rows.iter().find(|row| row.action == Some(action) && row.target.ends_with(end)).unwrap();
    assert_eq!(find(Action::WroteFile, r"\3.dll").whose, Whose::Both);
    let new = find(Action::WroteFile, r"\5.dll");
    assert_eq!((new.whose, new.left, new.right, new.left_step), (Whose::Right, 0, 1, None));
    assert!(new.right_step.is_some());
    let key = find(Action::SetValue, r"\Run\RSTest");
    assert_eq!((key.whose, key.target.contains(r"S-1-5-21-*\")), (Whose::Both, true), "the same key of somebody else: {}", key.target);
    assert_eq!(find(Action::CreatedFile, "x.dll").target, r"C:\Users\*\AppData\Local\Temp\is-*.tmp\x.dll");
    // Another number is not another process.
    assert_eq!(rows.iter().filter(|row| row.action == Some(Action::StartedProcess)).map(|row| row.whose).collect::<Vec<_>>(), [Whose::Both]);
    assert!(rows.iter().any(|row| row.kind == "finding" && row.whose == Whose::Both), "both set themselves to start with Windows");
    assert_eq!(balance.left + balance.right + balance.both, rows.len());
    assert_eq!((balance.left, balance.left_score > 0), (0, true));
    let (same, _) = compare(&place.setup, &rules.book, &left, &left).unwrap();
    assert_eq!((same.left, same.right), (0, 0));
}

#[test]
fn a_moment_shows_who_was_there() {
    let place = Place::new("Moment");
    let id = place.watched("App", 10, &[]);
    let timeline = Recordings::new(&place.setup).timeline(&id).unwrap();
    assert_eq!(timeline.length(), 9_000_000);
    let names = |time| timeline.moment(time).map(|moment| (moment.steps, moment.alive.iter().map(|one| (one.name.clone(), one.busy)).collect::<Vec<_>>(), moment.ended)).unwrap();
    let (setup, helper) = ("setup.exe 101".to_owned(), "helper.exe 102".to_owned());
    assert_eq!(names(0), (1, vec![(setup.clone(), 1), (helper.clone(), 0)], 0));
    assert_eq!(names(1_004_000), (6, vec![(setup.clone(), 0), (helper, 5)], 0));
    assert_eq!(names(6_000_000), (12, vec![(setup, 0)], 1));
    let last = timeline.moment(u64::MAX).unwrap();
    assert_eq!((last.steps, last.last[0].index, last.last[0].data["action"].as_str()), (13, 12, Some("sent")));
}

#[test]
fn summaries_are_kept_until_the_rules_change() {
    let place = Place::new("Brief");
    let id = place.watched("App", 3, &[run_key("3")]);
    let (recordings, book) = (Recordings::new(&place.setup), Rulebook::new(&place.setup));
    let rules = book.now().unwrap();
    assert!(recordings.listed(&rules).unwrap()[0].summary.is_none());
    let summary = recordings.summarize(&id, &rules).unwrap();
    assert!(summary.score.unwrap() > 0 && summary.findings > 0 && summary.size > 0);
    assert_eq!((summary.steps, summary.processes, summary.seconds), (7, 2, 9));
    let listed = recordings.listed(&rules).unwrap();
    assert_eq!(listed[0].summary, Some(summary));
    let page = Kept::Recordings(listed).page(List::Recordings, &Query { search: "kind:watch score:>0 state:finished".into(), ..Query::default() }).unwrap();
    assert_eq!(page.fitting, 1);
    // Another rule, and the old answer no longer counts.
    fs::create_dir_all(&book.folder).unwrap();
    fs::write(book.folder.join("own.yml"), "title: RSTest wrote\nid: rstest-wrote\nlevel: critical\ndetection:\n  a:\n    action: wroteFile\n  condition: a\n").unwrap();
    let rules = book.reload().unwrap();
    assert!(recordings.listed(&rules).unwrap()[0].summary.is_none());
}

#[test]
fn reports_say_everything_and_no_names() {
    let place = Place::new("Report");
    let evil = Step { note: "<script>alert(1)</script>".into(), ..Step::new(Action::WroteFile, format!(r"{}\RSTest</title><img src=x>", env::var("USERPROFILE").unwrap())) };
    let id = place.watched("Fern <b>Notes</b>", 3, &[run_key("3"), evil]);
    let recordings = Recordings::new(&place.setup);
    recordings.describe(&id, "", &["<i>tag".into()], "note </main>").unwrap();
    let rules = Rulebook::new(&place.setup).now().unwrap();
    let report = Dossier::gather(&place.setup, &rules, &id).unwrap();
    let (page, plain, stix) = (report.html(), report.json().unwrap(), report.stix().unwrap());
    for (kind, text) in [("page", &page), ("json", &plain), ("stix", &stix)] {
        let user = env::var("USERPROFILE").unwrap().to_lowercase();
        assert!(!text.to_lowercase().contains(&user) && !text.to_lowercase().contains(&user.replace('\\', r"\\")), "{kind} names the person");
    }
    for forbidden in ["<script", "<img src=x", "<b>Notes", "<i>tag", "</main> ", "http://", "https://", "url("] {
        assert!(!page.contains(forbidden), "{forbidden}");
    }
    assert!(page.contains("Fern &lt;b&gt;Notes&lt;/b&gt;") && page.contains("Findings") && page.contains("<svg") && page.contains("192.0.2.7"));
    let plain: Value = serde_json::from_str(&plain).unwrap();
    assert_eq!((plain["recording"]["name"].as_str(), plain["contacts"][0]["address"].as_str()), (Some("Fern <b>Notes</b>"), Some("192.0.2.7")));
    assert!(plain["findings"].as_array().is_some_and(|all| !all.is_empty()));

    let bundle: Value = serde_json::from_str(&stix).unwrap();
    let objects = bundle["objects"].as_array().unwrap();
    let ids: HashMap<&str, &str> = objects.iter().map(|object| (object["id"].as_str().unwrap(), object["type"].as_str().unwrap())).collect();
    assert_eq!(ids.len(), objects.len());
    // Everything that is pointed to is there.
    fn references<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
        if let Value::Object(all) = value {
            for (name, value) in all {
                match value {
                    Value::String(id) if name.ends_with("_ref") => found.push(id),
                    Value::Array(all) if name.ends_with("_refs") => found.extend(all.iter().filter_map(Value::as_str)),
                    value => references(value, found),
                }
            }
        }
    }
    let mut found = Vec::new();
    objects.iter().for_each(|object| references(object, &mut found));
    assert!(found.len() > 5 && found.iter().all(|id| ids.contains_key(id)));
    for kind in ["report", "malware-analysis", "observed-data", "attack-pattern", "ipv4-addr", "domain-name", "network-traffic", "file", "directory", "process"] {
        assert!(ids.values().any(|known| *known == kind), "{kind}");
    }
    if let Some(folder) = env::var_os("RSTEST_KEEP").map(PathBuf::from) {
        fs::write(folder.join("report.html"), &page).unwrap();
        fs::write(folder.join("report.stix.json"), &stix).unwrap();
    }
}

#[test]
fn reports_of_the_sandbox_have_its_files_and_screens() {
    let place = Place::new("Boxed");
    let recordings = Recordings::new(&place.setup);
    let (id, folder) = recordings.make_room().unwrap();
    let timeline = Timeline::create(&folder.join("timeline"), false).unwrap();
    place.fill(&timeline, 3, &[]);
    timeline.finish().unwrap();
    drop(timeline);
    fs::create_dir_all(folder.join("dropped")).unwrap();
    fs::create_dir_all(folder.join("screens")).unwrap();
    fs::write(folder.join(r"dropped\0.bin"), "abc").unwrap();
    fs::write(folder.join(r"screens\0.png"), "picture").unwrap();
    fs::write(folder.join("run.json"), r#"{"seconds":9,"dropped":[{"path":"C:\\RSTest\\a.dll","size":3,"isKept":true},{"path":"C:\\RSTest\\b.dll","size":9,"isKept":false}],"shots":[{"time":1000,"pressed":"Next"}],"requests":[{"time":5,"protocol":"http","host":"rstest.example","address":"192.0.2.9","port":80,"method":"GET","url":"http://rstest.example/a?x=1","agent":"","status":200,"sent":1,"received":2,"note":""}],"clues":[{"kind":"wallet","value":"1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa","note":"Bitcoin","from":["RSTest_a.exe"]}],"baits":[{"path":"C:\\Users\\x\\Documents\\RSTest_plan.docx","kind":"documents","acts":["read"],"by":["RSTest_a.exe 7"]}]}"#).unwrap();
    let about = Sandboxed { file: "RSTest_a.exe".into(), sha256: "ab".repeat(32), machine: "Hyper-V".into(), network: "Simulated".into(), seconds: 9, ended: "Ended by itself".into(), settings: vec!["1000 kbit/s".into()], gaps: vec![] };
    recordings.settle(&id, "RSTest_a.exe", 1_798_675_200, about, &HashMap::new()).unwrap();
    let rules = Rulebook::new(&place.setup).now().unwrap();
    let report = Dossier::gather(&place.setup, &Arc::clone(&rules), &id).unwrap();
    let page = report.html();
    // The sum of "abc".
    assert!(page.contains("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad") && page.contains("data:image/png;base64,cGljdHVyZQ==") && page.contains("pressed Next"));
    let bundle: Value = serde_json::from_str(&report.stix().unwrap()).unwrap();
    let analysis = bundle["objects"].as_array().unwrap().iter().find(|object| object["type"] == "malware-analysis").unwrap();
    assert_eq!((analysis["analysis_started"].as_str(), analysis["sample_ref"].as_str().is_some_and(|id| id.starts_with("file--"))), (Some("2026-12-31T00:00:00.000Z"), true));
    assert!(bundle["objects"].as_array().unwrap().iter().any(|object| object["type"] == "url"));
    assert!(page.contains("1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa") && page.contains("RSTest_plan.docx"));

    // Everything that can be asked about the run itself.
    let fits = |question: &str| ask(&place.setup, &rules.book, question).unwrap_or_else(|error| panic!("{question}: {error}")).0.fitting == 1;
    for question in [
        "sha256:abab*", "domain:example url:*/a?x=1", "domain:rstest.example", "ip:192.0.2.9", "wallet:1A1z*", "from:2026-12-30", "from:2026-12-31 to:2026-12-31", "in:sandbox AND NOT in:pc", "ip:10.0.0.1 OR domain:rstest.example", "NOT family:*", "ip:10.0.0.1 ip:192.0.2.9",
    ] {
        assert!(fits(question), "{question}");
    }
    for question in ["sha256:cd*", "domain:test.example", "ip:192.0.2.1", "wallet:bc1*", "from:2027-01-01", "to:2026-12-30", "family:*", "in:sandbox ip:10.0.0.1", "technique:T9999"] {
        assert!(!fits(question), "{question}");
    }

    // Everything of it in one locked file.
    let to = place.folder.join("all.zip");
    residue_engine::package::save(&place.setup, &rules, &id, &to).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&to).unwrap()).unwrap();
    let names: Vec<String> = zip.file_names().map(|name| name.unwrap().into_owned()).collect();
    for name in ["report.html", "report.json", "report.stix.json", "screens/0.png", "dropped/0 a.dll"] {
        assert!(names.iter().any(|known| known == name), "{name}: {names:?}");
    }
    assert!(!names.iter().any(|name| name.starts_with("dropped/1")), "one that was not kept is not there");
    assert!(zip.by_name("dropped/0 a.dll").is_err(), "it is locked");
    let mut text = String::new();
    std::io::Read::read_to_string(&mut zip.by_name_decrypt("dropped/0 a.dll", residue_engine::package::PASSWORD.as_bytes()).unwrap(), &mut text).unwrap();
    assert_eq!(text, "abc");
    // One that cannot be made leaves the older one alone, and nothing half done next to it.
    drop(zip);
    let before = fs::read(&to).unwrap();
    assert!(residue_engine::package::save(&place.setup, &rules, "1-0", &to).is_err());
    assert_eq!(fs::read(&to).unwrap(), before);
    assert!(!place.folder.join("all.zip.part").exists());
}
