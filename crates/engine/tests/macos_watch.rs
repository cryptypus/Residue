#![cfg(target_os = "macos")]

use std::{fs, process::{Command, Stdio}, thread, time::{Duration, Instant}};
use residue_engine::{Setup, lists::Query, watching::Watching};

#[test]
fn samples_children_and_exits_without_probes() {
    let root = std::env::temp_dir().join(format!("RSTest_MacWatch_{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let file_path = root.join("held file.txt");
    let file = fs::File::create(&file_path).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let setup = Setup { data: root.clone(), windows: String::new(), folders: vec![], keys: vec![], only_tests: true };
    let watching = Watching::new(&setup, &root);
    // Watch this test executable so unrelated shell processes cannot be selected.
    let own = std::env::current_exe().unwrap();
    watching.start("sample", own.to_str().unwrap()).unwrap();
    let mut child = Command::new("/bin/sleep").arg("30").stdout(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let found = loop {
        let (_, progress) = watching.so_far("sample").unwrap();
        if progress.processes.iter().any(|p| p.id == child.id()) { break true; }
        if Instant::now() >= deadline { break false; }
        thread::sleep(Duration::from_millis(50));
    };
    child.kill().unwrap();
    child.wait().unwrap();
    thread::sleep(Duration::from_millis(1500));
    let (_, _, timeline) = watching.stop("sample").unwrap();
    timeline.finish().unwrap();
    let page = timeline.page(&Query::default()).unwrap();
    let rows: Vec<_> = page.rows.iter().map(|row| &row.data).collect();
    let child_start = rows.iter().any(|r| r["id"] == child.id() && r["action"] == "startedProcess" && r["source"] == "snapshot");
    let child_exit = rows.iter().any(|r| r["id"] == child.id() && r["action"] == "ended");
    let file_seen = rows.iter().any(|r| r["action"] == "openedFile" && r["target"].as_str().is_some_and(|p| p.ends_with("held file.txt")));
    let socket_seen = rows.iter().any(|r| r["action"] == "listened" && r["target"].as_str().is_some_and(|p| p.ends_with(&format!(":{port}"))));
    drop(file);
    drop(listener);
    watching.stop_all();
    fs::remove_dir_all(root).unwrap();
    assert!(found, "child was not discovered");
    assert!(child_start && child_exit, "missing child lifecycle: {rows:?}");
    assert!(file_seen && socket_seen, "missing file or socket observation: {rows:?}");
}
