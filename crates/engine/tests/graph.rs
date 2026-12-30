//! Who did what to whom, seen with the sample program and with made-up steps.

use std::{env, fs, path::PathBuf, thread, time::Duration};

use residue_core::steps::{Action, Origin, Step};
use residue_engine::{Setup, graph::{EdgeKind, Graph, NodeKind}, timeline::{Depth, New, Participant, Timeline}, watching::Watching};

fn has(graph: &Graph, from: &str, to: &str, kind: EdgeKind) -> bool {
    let name = |id: &str| graph.nodes.iter().find(|node| node.id == id).map(|node| node.name.clone()).unwrap_or_default();
    graph.edges.iter().any(|edge| edge.kind == kind && name(&edge.from) == from && name(&edge.to) == to)
}

#[test]
fn work_given_away_is_followed() {
    let root = env::temp_dir().join(format!("RSTest_Graph_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let probes = env::current_exe().unwrap().ancestors().find(|folder| folder.join("residue-probe64.dll").is_file()).expect("build the probe first").to_owned();
    let program = root.join("RSTest_Sample.exe").to_string_lossy().into_owned();
    fs::copy(probes.join("RSTest_Sample.exe"), &program).unwrap();
    let setup = Setup { data: root.join("data"), windows: env::var("SystemRoot").unwrap(), folders: vec![], keys: vec![], only_tests: true };
    let watching = Watching::new(&setup, &probes);
    watching.launch("one", &program, &format!("hand \"{}\"", root.display())).unwrap();
    for _ in 0..200 {
        if watching.so_far("one").unwrap().1.is_over {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let (_, progress, timeline) = watching.stop("one").unwrap();
    timeline.finish().unwrap();
    let graph = timeline.graph().unwrap();
    let text = format!("{:#?}\n{:#?}", graph.edges, progress.processes);
    let copy = progress.processes.iter().find(|process| process.name == "RSTest_Copy.exe").unwrap_or_else(|| panic!("the task was not followed: {text}"));
    assert_eq!((copy.via.as_deref(), copy.depth.clone(), copy.exit), (Some("task RSTest_Handed"), Depth::Joined, Some(0)), "{text}");
    assert!(has(&graph, "RSTest_Sample.exe", "RSTest_Copy.exe", EdgeKind::Handed), "{text}");
    assert!(has(&graph, "RSTest_Sample.exe", "RSTest_Sample.exe", EdgeKind::Started), "{text}");
    assert!(has(&graph, "RSTest_Sample.exe", "schtasks.exe", EdgeKind::Started), "{text}");
    assert!(has(&graph, "RSTest_Sample.exe", "Task Scheduler", EdgeKind::Handed), "{text}");
    assert!(has(&graph, "RSTest_Sample.exe", "RSTest_Copy.exe", EdgeKind::File), "{text}");
    assert!(has(&graph, "RSTest_Sample.exe", "RSTest_Sample.exe", EdgeKind::Pipe), "{text}");
    // The file, who wrote it, and who used it.
    let shared = timeline.links(&format!(r"{}\RSTest_shared.txt", root.display())).unwrap();
    let who = |action| shared.uses.iter().filter(|found| found.action == action).map(|found| found.process.split(' ').next().unwrap()).collect::<Vec<_>>();
    assert_eq!((who(Action::WroteFile), who(Action::ReadFile).len()), (vec!["RSTest_Sample.exe"], 2), "{shared:#?}");
    let ran = timeline.links(&format!(r"{}\rstest_COPY.exe", root.display())).unwrap();
    assert_eq!((ran.ran_as.len(), ran.uses.is_empty()), (1, false), "{ran:#?}");
    assert!(ran.led_to.iter().any(|link| link.action == Action::CreatedFile && link.target.contains("RSTest_taken_")), "{ran:#?}");
    drop((timeline, watching));
    fs::remove_dir_all(&root).unwrap();
}

struct Made(PathBuf, Timeline);

impl Made {
    fn new(name: &str, processes: &[(u32, u32, &str)]) -> Self {
        let folder = env::temp_dir().join(format!("RSTest_Graph_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let timeline = Timeline::create(&folder, true).unwrap();
        for (id, parent, path) in processes {
            timeline.join(Participant { id: *id, parent: *parent, name: path.rsplit('\\').next().unwrap().into(), path: (*path).into(), depth: Depth::Whole, unwatched: vec![], exit: None, via: None }).unwrap();
        }
        Self(folder, timeline)
    }
    fn add(&self, steps: &[(u16, Action, &str, &str, u64)]) {
        self.1.write(|add| {
            for (time, (process, action, target, note, amount)) in steps.iter().enumerate() {
                add(New { time: time as u64 * 10, process: *process, thread: 1, origin: Origin::App, step: Step { note: (*note).into(), amount: *amount, ..Step::new(*action, *target) }, call: None });
            }
        }).unwrap();
        self.1.save(u64::MAX).unwrap();
    }
}

#[test]
fn everything_is_linked() {
    use Action::*;
    let made = Made::new("links", &[(10, 0, r"C:\a\setup.exe"), (11, 10, r"C:\t\new.exe"), (12, 10, r"C:\b\other.exe")]);
    made.add(&[
        (0, CreatedFile, r"C:\t\new.tmp", "", 0), (0, WroteFile, r"C:\t\new.tmp", "", 900), (0, RenamedFile, r"C:\t\new.exe", r"C:\t\new.tmp", 0), (0, StartedProcess, r"C:\T\New.exe", "new.exe --x", 11),
        (1, LookedUp, "host.example", "10.0.0.1, 10.0.0.2", 0), (1, Connected, "10.0.0.2:443", "", 0), (1, WroteMemory, "other.exe 12", "", 5), (1, StartedService, "Fern", "", 0), (2, ReadFile, r"c:\t\NEW.exe", "", 9),
    ]);
    // Asked twice, because a live watch grows.
    let first = made.1.graph().unwrap();
    assert_eq!(first, made.1.graph().unwrap());
    for (from, to, kind) in [("setup.exe", "new.exe", EdgeKind::Started), ("new.exe", "other.exe", EdgeKind::Injected), ("new.exe", "Fern", EdgeKind::Handed), ("setup.exe", "other.exe", EdgeKind::File), ("setup.exe", "other.exe", EdgeKind::Started)] {
        assert!(has(&first, from, to, kind), "{from} {to} {kind:?} in {:#?}", first.edges);
    }
    assert_eq!(first.nodes.iter().find(|node| node.name == "new.exe").unwrap().line, "new.exe --x");
    assert_eq!(first.nodes.iter().filter(|node| node.kind == NodeKind::Service).count(), 1);
    let file = made.1.links(r"C:\t\new.exe").unwrap();
    assert_eq!((file.ran_as.as_slice(), file.also.as_slice()), (["new.exe 11".to_owned()].as_slice(), [r"C:\t\new.tmp".to_owned()].as_slice()), "{file:#?}");
    assert!(file.led_to.iter().any(|link| link.action == Connected && link.target == "10.0.0.2:443"));
    assert_eq!(file.uses.iter().map(|found| (found.process.as_str(), found.action)).collect::<Vec<_>>(), [("setup.exe 10", RenamedFile), ("setup.exe 10", StartedProcess), ("other.exe 12", ReadFile)]);
    let host = made.1.links("10.0.0.2:443").unwrap();
    assert_eq!((host.also.as_slice(), host.uses.len()), (["host.example".to_owned()].as_slice(), 1));
    let process = made.1.links("new.exe 11").unwrap();
    assert!(process.led_to.iter().any(|link| link.action == WroteMemory && link.target == "other.exe 12") && process.uses.is_empty());
    drop(made.1);
    let _ = fs::remove_dir_all(made.0);
}

fn book(more: &str) -> std::sync::Arc<residue_rules::Book> {
    let folder = env::temp_dir().join(format!("RSTest_Book_{}_{}", std::process::id(), more.len()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("mine.yml"), more).unwrap();
    let book = residue_rules::Book::load(Some(&folder), &Default::default());
    fs::remove_dir_all(&folder).unwrap();
    book.into()
}

#[test]
fn steps_become_findings() {
    use Action::*;
    use residue_engine::lists::Query;
    let made = Made::new("findings", &[(10, 0, r"C:\a\setup.exe"), (11, 10, r"C:\t\new.exe")]);
    let run = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    made.add(&[
        (0, CreatedFile, r"C:\t\New.exe", "", 0), (0, StartedProcess, r"C:\T\new.exe", "new.exe --x", 11), (1, SetValue, run, "Fern", 9), (1, SetValue, run, "Fern", 9),
        (1, LookedUp, "host.example", "9.0.0.1", 0), (1, Connected, "9.0.0.1:443", "", 0), (1, OpenedFile, r"C:\a.txt", "", 0),
    ]);
    made.1.tell(run, "Fern", r"C:\t\new.exe -s".into());
    let theirs = "title: Theirs\nlogsource: {category: registry_set, product: windows}\ndetection:\n  a: {TargetObject|endswith: '\\CurrentVersion\\Run\\Fern', Details|contains: 'new.exe', Image|endswith: '\\new.exe', ParentImage|endswith: '\\setup.exe', CommandLine|contains: '--x'}\n  condition: a\n---\ntitle: Host\nlogsource: {category: network_connection}\ndetection:\n  a: {DestinationHostname: host.example}\n  condition: a\n";
    let rules = book(theirs);
    let found = made.1.findings(&rules).unwrap();
    let ids: Vec<(&str, usize)> = found.findings.iter().map(|finding| (finding.id.as_str(), finding.count)).collect();
    for wanted in [("startup-run", 2), ("wrote-and-ran", 1), ("wrote-programs", 1), ("connected", 1), ("Theirs", 2), ("Host", 1)] {
        assert!(ids.contains(&wanted), "{wanted:?} in {ids:?}");
    }
    assert_eq!((ids.len(), found.score), (6, 4), "{ids:?}");
    // From a finding to its exact steps.
    let query = |search: &str| Query { search: search.into(), ..Query::default() };
    assert_eq!(made.1.indexes(&query("finding:startup-run")).unwrap(), [2, 3]);
    assert_eq!(made.1.indexes(&query("finding:startup-run finding:host")).unwrap(), [2, 3, 5]);
    // Later steps count too, and other rules start anew.
    made.add(&[(1, SetValue, run, "Fern", 9)]);
    assert_eq!(made.1.findings(&rules).unwrap().findings.iter().find(|finding| finding.id == "Theirs").unwrap().count, 3);
    assert_eq!(made.1.indexes(&query("finding:startup-run")).unwrap(), [2, 3, 7]);
    let fewer = made.1.findings(&book("")).unwrap();
    assert_eq!(fewer.findings.len(), 4);
    assert!(made.1.indexes(&query("finding:theirs")).unwrap().is_empty());
    let folder = made.0.clone();
    drop(made.1);
    let _ = fs::remove_dir_all(folder);
}

#[test]
fn many_different_ones_are_needed() {
    let made = Made::new("many", &[(10, 0, r"C:\a\x.exe")]);
    let names: Vec<String> = (0..120).map(|number| format!(r"C:\Users\a\Documents\{number}.docx.locked")).collect();
    let add = |from: usize, to: usize| made.add(&names[from..to].iter().map(|name| (0, Action::RenamedFile, name.as_str(), "", 0)).collect::<Vec<_>>());
    let rules = book("");
    let ids = || {
        let mut ids: Vec<(String, usize)> = made.1.findings(&rules).unwrap().findings.into_iter().map(|finding| (finding.id, finding.count)).collect();
        ids.sort();
        ids
    };
    // The same one again is still one.
    add(0, 4);
    add(0, 4);
    assert_eq!(ids(), []);
    add(4, 60);
    add(0, 60);
    assert_eq!(ids(), [("renamed-endings".to_owned(), 124)]);
    add(60, 120);
    assert_eq!(ids(), [("mass-change".to_owned(), 184), ("renamed-endings".to_owned(), 184)]);
    let folder = made.0.clone();
    drop(made.1);
    let _ = fs::remove_dir_all(folder);
}
