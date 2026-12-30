//! Speed, lost events and slowdown: cargo test --release -p residue-engine --test measure -- --ignored --nocapture

use std::{env, fs, path::Path, thread, time::{Duration, Instant}};

use residue_engine::{Setup, lists::{Filter, Query}, watching::Watching};
use residue_platform::{probe::Sleeping, processes::Held};

/// Seconds that the sample says its work took. It starts just as a watched one does, with a window of its own:
/// Windows runs the program in front faster than one without a window, by more than what is measured here.
fn alone(program: &Path, folder: &Path, words: &str, count: usize) -> f64 {
    let result = folder.join("RSTest_seconds.txt");
    let _ = fs::remove_file(&result);
    let sleeping = Sleeping::new(program.to_str().unwrap(), &format!("{words} \"{}\" {count}", folder.display())).unwrap();
    let held = Held::open(sleeping.id).unwrap();
    sleeping.wake();
    let start = Instant::now();
    while held.exit().is_none() {
        assert!(start.elapsed() < Duration::from_secs(60));
        thread::sleep(Duration::from_millis(100));
    }
    fs::read_to_string(&result).unwrap().trim().parse().unwrap()
}

#[test]
#[ignore = "measures for about a minute"]
fn speed_loss_and_slowdown() {
    let root = env::temp_dir().join(format!("RSTest_Measure_{}", std::process::id()));
    fs::create_dir_all(&root).unwrap();
    let target = env::current_exe().unwrap().ancestors().map(|folder| folder.with_file_name("debug")).find(|folder| folder.join("residue-probe64.dll").is_file()).unwrap();
    let program = root.join("RSTest_Sample.exe");
    fs::copy(target.join("RSTest_Sample.exe"), &program).unwrap();
    let watching = Watching::new(&Setup { data: root.join("data"), windows: env::var("SystemRoot").unwrap(), folders: vec![], keys: vec![], only_tests: true }, &target);
    for (words, count) in [("some", 15_000), ("many", 300_000)] {
        let (mut times, mut ratios) = (Vec::new(), Vec::new());
        let mut lost = 0;
        let mut steps = 0;
        let mut slowest = Duration::ZERO;
        let mut searched = Duration::ZERO;
        // In turns, and the middle one counts: one pair alone differs by a sixth from run to run.
        for _ in 0..3 {
            let alone = alone(&program, &root, words, count);
            fs::remove_file(root.join("RSTest_seconds.txt")).unwrap();
            watching.launch(words, program.to_str().unwrap(), &format!("{words} \"{}\" {count}", root.display())).unwrap();
            let start = Instant::now();
            let progress = loop {
                thread::sleep(Duration::from_millis(500));
                // What the window asks for every second.
                let ask = Instant::now();
                let (_, progress) = watching.so_far(words).unwrap();
                watching.timeline(words).unwrap().page(&Query::default()).unwrap();
                slowest = slowest.max(ask.elapsed());
                if progress.is_over {
                    break progress;
                }
                assert!(start.elapsed() < Duration::from_secs(60));
            };
            let (.., timeline) = watching.stop(words).unwrap();
            let watched: f64 = fs::read_to_string(root.join("RSTest_seconds.txt")).unwrap().trim().parse().unwrap();
            let ask = Instant::now();
            let query = Query { search: "RSTest_many".into(), filters: vec![Filter { field: "action".into(), value: "readFile".into() }], ..Query::default() };
            assert!(timeline.page(&query).unwrap().fitting > 0);
            searched = searched.max(ask.elapsed());
            assert!(timeline.len() as u64 + progress.lost >= 3 * count as u64);
            lost += progress.lost;
            steps += timeline.len();
            times.push(format!("{alone:.2} / {watched:.2}"));
            ratios.push(watched / alone);
        }
        ratios.sort_by(f64::total_cmp);
        println!("{words}: {steps} steps, {lost} lost. Seconds alone / watched: {}, slowdown x{:.2} (x{:.2} to x{:.2}). Slowest answer to the window {slowest:.0?}, slowest search {searched:.0?}", times.join(", "), ratios[1], ratios[0], ratios[2]);
    }
    drop(watching);
    fs::remove_dir_all(&root).unwrap();
}
