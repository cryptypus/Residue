//! The real machine of Hyper-V, run by scripts/test-machine.ps1. Only the sample program and small scripts of this project run in it.

use std::{env, fs, path::{Path, PathBuf}, thread, time::{Duration, Instant}};

use residue_engine::{Setup, lists::Query, recording::{Recording, Recordings}};
use residue_platform::{files, registry};
use residue_sandbox::{bait::Bait, host::{self, Live, Sample}, machine::Machines, net::{Server, Traffic}, words::{Network, Options, Own, Run}};

struct Place {
    setup: Setup,
    machines: Machines,
    work: PathBuf,
}

fn ask(name: &str) -> String {
    env::var(name).unwrap_or_else(|_| panic!("{name} is missing"))
}

impl Place {
    fn new() -> Self {
        let work = PathBuf::from(ask("RSTEST_MACHINE_DATA"));
        fs::create_dir_all(&work).unwrap();
        let setup = Setup {
            data: work.join("data"),
            windows: env::var("SystemRoot").unwrap(),
            folders: vec![files::Root { path: work.join("Apps").to_string_lossy().into_owned(), depth: 1 }],
            keys: vec![registry::Root { path: r"HKCU\Software\RSTest_Machine".into() }],
            only_tests: true,
        };
        let machines = Machines::new(&setup, Path::new(&ask("RSTEST_TOOLS")), None);
        Self { setup, machines, work }
    }

    /// Ends the session once the program has ended, as somebody would who is asked.
    fn whole(&self, sample: Sample, live: &Live) -> std::io::Result<Recording> {
        std::thread::scope(|scope| {
            let run = scope.spawn(|| self.machines.run(&self.setup, sample, live));
            while !run.is_finished() && !live.now().1.has_ended {
                std::thread::sleep(Duration::from_millis(200));
            }
            if !run.is_finished() {
                live.stop();
            }
            run.join().unwrap()
        })
    }

    fn run(&self, name: &str, file: &Path, options: Options, live: &Live) -> Result<(Recording, Run), String> {
        let begun = Instant::now();
        let sample = Sample { name: name.into(), file, link: None, sha256: "00".into(), options, rules: &[], machine: String::new() };
        let recording = self.whole(sample, live).map_err(|error| format!("{error} (after {:?}, {:?})", begun.elapsed(), live.now()))?;
        let run: Run = host::read(&self.setup, &recording.id).map_err(|error| error.to_string())?;
        println!("  {name}: {:?} in all, {} s inside, ended: {}, {} pictures, gaps: {:?}", begun.elapsed(), run.seconds, run.ended, run.shots.len(), run.gaps);
        println!("  recording {}", recording.id);
        println!("  pressed: {:?}", run.shots.iter().filter_map(|shot| shot.pressed.as_deref()).collect::<Vec<_>>());
        for request in &run.requests {
            println!("  request {}", format!("{request:?}").chars().take(400).collect::<String>());
        }
        Ok((recording, run))
    }

    fn open(&self, link: &str, options: Options) -> Result<(Recording, Run), String> {
        let sample = Sample { name: link.into(), file: Path::new(""), link: Some(link.into()), sha256: String::new(), options, rules: &[], machine: String::new() };
        let recording = self.whole(sample, &Live::default()).map_err(|error| error.to_string())?;
        let run: Run = host::read(&self.setup, &recording.id).map_err(|error| error.to_string())?;
        println!("  {link}: {} s, ended: {}, {} pictures, {} requests, gaps: {:?}, recording {}", run.seconds, run.ended, run.shots.len(), run.requests.len(), run.gaps, recording.id);
        Ok((recording, run))
    }

    fn script(&self, name: &str, text: &str, options: Options) -> Result<(Recording, Run), String> {
        let file = self.work.join(name);
        fs::write(&file, text.replace('\n', "\r\n")).unwrap();
        self.run(name, &file, options, &Live::default())
    }

    fn first(&self) -> String {
        self.machines.look().machines.first().map(|machine| machine.id.clone()).unwrap_or_default()
    }

    /// What the file wrote inside.
    fn text(&self, of: &(Recording, Run), name: &str) -> Option<String> {
        let at = of.1.dropped.iter().position(|file| file.path.ends_with(name))?;
        let bytes = fs::read(host::folder_of(&self.setup, &of.0.id).ok()?.join("dropped").join(format!("{at}.bin"))).ok()?;
        Some(String::from_utf8_lossy(&bytes).chars().take(300).collect())
    }
}

fn sample() -> PathBuf {
    env::current_exe().unwrap().ancestors().map(|folder| folder.join("RSTest_Sample.exe")).find(|file| file.is_file()).expect("build the sample first")
}

fn options(network: Network, seconds: u32, words: &str) -> Options {
    Options { seconds, network, opens_https: network != Network::Off, clicks: true, words: words.into(), ..Options::default() }
}

fn check(is_so: bool, what: impl Into<String>) -> Result<(), String> {
    if is_so { Ok(()) } else { Err(what.into()) }
}

const STATE: &str = "@echo off\ncd /d \"%USERPROFILE%\\Desktop\"\nif exist RSTest_marker.txt (echo dirty> RSTest_state.txt) else (echo clean> RSTest_state.txt)\necho x> RSTest_marker.txt\n";
/// The first word is an address in the network of this home.
const NET: &str = "@echo off\ncd /d \"%USERPROFILE%\\Desktop\"\ncurl.exe -s -m 20 -o RSTest_plain.txt http://example.com/\ncurl.exe -s -m 20 -o RSTest_secret.txt https://example.com/\ncurl.exe -s -m 8 -o RSTest_home.txt http://%1/\necho plain %ERRORLEVEL% > RSTest_codes.txt\ncurl.exe -s -m 8 -o RSTest_direct.txt http://1.1.1.1/\necho direct %ERRORLEVEL% >> RSTest_codes.txt\n";

/// Reads what was planted, and tries the servers.
const LURE: &str = "@echo off\ncd /d \"%USERPROFILE%\"\nfor /r Documents %%f in (*) do type \"%%f\" > nul\ncd Desktop\nif exist \"%USERPROFILE%\\Documents\\RSTest_own.txt\" copy \"%USERPROFILE%\\Documents\\RSTest_own.txt\" RSTest_brought.txt\ncurl.exe -s -m 20 -w %%{time_total} -o RSTest_page.txt http://own.example/page > RSTest_time.txt\ncurl.exe -s -m 8 -o RSTest_blocked.txt http://sub.blocked.example/\necho %ERRORLEVEL% > RSTest_code.txt\ncurl.exe -s -m 8 -o RSTest_port.txt http://free.example:8081/\nreg query \"HKCU\\Control Panel\\International\" /v LocaleName > RSTest_region.txt\necho %DATE%> RSTest_date.txt\n";

fn step(place: &Place, name: &str) -> Result<(), String> {
    match name {
        "look" => { println!("  {:?}", place.machines.look()); Ok(()) }
        "make" => place.machines.make(&ask("RSTEST_IMAGE"), &ask("RSTEST_FOLDER")).map_err(|error| error.to_string()),
        "update" => place.machines.update(&place.first()).map_err(|error| error.to_string()),
        "remove" => place.machines.remove(&place.first()).map_err(|error| error.to_string()),
        "wizard" => {
            let done = place.run("RSTest_Sample.exe", &sample(), options(Network::Off, 60, r"wizard C:\Users\User\RSTest_Apps"), &Live::default())?;
            check(done.1.shots.iter().filter(|shot| shot.pressed.is_some()).count() == 4, "not every button was pressed")?;
            check(place.text(&done, "RSTest_installed.txt").as_deref() == Some("installed by the wizard"), "the installed file did not arrive")?;
            let timeline = Recordings::new(&place.setup).timeline(&done.0.id).map_err(|error| error.to_string())?;
            let found = timeline.page(&Query { search: "RSTest_installed.txt".into(), ..Query::default() }).ok_or("there is no page")?.fitting;
            check(found > 0, "the timeline does not show the file")
        }
        "calls" => {
            let done = place.run("RSTest_Sample.exe", &sample(), options(Network::Off, 60, r"new-calls C:\Users\User\RSTest_Calls"), &Live::default())?;
            println!("  {:?}", done.0.sandbox);
            check(done.1.gaps.is_empty(), "something is missing")
        }
        "reset" => {
            for _ in 0..2 {
                let done = place.script("RSTest_state.cmd", STATE, options(Network::Off, 30, ""))?;
                let state = place.text(&done, "RSTest_state.txt");
                check(state.as_deref().map(str::trim) == Some("clean"), format!("{state:?}"))?;
            }
            Ok(())
        }
        "simulated" | "real" => {
            let network = if name == "real" { Network::Real } else { Network::Simulated };
            let done = place.script("RSTest_net.cmd", NET, options(network, 90, &ask("RSTEST_HOME")))?;
            for file in ["RSTest_plain.txt", "RSTest_secret.txt", "RSTest_home.txt", "RSTest_direct.txt", "RSTest_codes.txt"] {
                println!("  {file}: {:?}", place.text(&done, file));
            }
            let packets = host::folder_of(&place.setup, &done.0.id).unwrap().join("packets.pcapng");
            println!("  {:?} bytes of packets", fs::metadata(&packets).map(|about| about.len()).ok());
            check(packets.is_file() && place.text(&done, "RSTest_plain.txt").is_some() && place.text(&done, "RSTest_secret.txt").is_some(), "the network did not answer")?;
            check(name == "simulated" || place.text(&done, "RSTest_home.txt").is_none(), "THE NETWORK OF THIS HOME WAS REACHED")
        }
        "lure" => {
            let own = place.work.join("RSTest_own.txt");
            fs::write(&own, "a file of my own").unwrap();
            let done = place.script("RSTest_lure.cmd", LURE, Options {
                traffic: Traffic {
                    delay: 300,
                    block: vec!["blocked.example".into(), ":8081".into()],
                    servers: vec![Server { address: "own.example".into(), path: "/page".into(), status: 200, kind: "text/plain".into(), text: "my own answer".into(), file: String::new() }],
                    ..Traffic::default()
                },
                baits: vec![Bait::Documents, Bait::Browsers, Bait::Wallets, Bait::Keys, Bait::Accounts],
                own: vec![Own { file: own.to_string_lossy().into_owned(), to: "Documents".into() }],
                region: "de-DE".into(),
                date: Some(1_900_000_000),
                ..options(Network::Simulated, 60, "")
            })?;
            println!("  {:?}", done.0.sandbox);
            for bait in &done.1.baits {
                println!("  planted {bait:?}");
            }
            let text = |name: &str| place.text(&done, name);
            for file in ["RSTest_page.txt", "RSTest_time.txt", "RSTest_blocked.txt", "RSTest_code.txt", "RSTest_port.txt", "RSTest_region.txt", "RSTest_date.txt", "RSTest_brought.txt"] {
                println!("  {file}: {:?}", text(file));
            }
            check(text("RSTest_page.txt").as_deref() == Some("my own answer"), "the own server did not answer")?;
            check(text("RSTest_time.txt").and_then(|time| time.trim().parse::<f32>().ok()).is_some_and(|time| time >= 0.3), "nothing was slower")?;
            check(text("RSTest_blocked.txt").is_none() && text("RSTest_port.txt").is_none(), "something blocked was reached")?;
            check(done.1.baits.iter().any(|bait| bait.kind == "documents" && bait.acts.iter().any(|act| act == "read")), "nobody saw the planted documents being read")?;
            check(text("RSTest_brought.txt").as_deref() == Some("a file of my own"), "the own file is not there")?;
            check(text("RSTest_region.txt").is_some_and(|region| region.contains("de-DE")), "the region is another one")?;
            check(text("RSTest_date.txt").is_some_and(|date| date.contains("2030")), "the date is another one")
        }
        "link" => {
            let done = place.open("https://example.com/", options(Network::Simulated, 45, ""))?;
            for request in done.1.requests.iter().take(12) {
                println!("  request {}", format!("{request:?}").chars().take(300).collect::<String>());
            }
            check(done.1.requests.iter().any(|request| request.host == "example.com"), "the page was not asked for")
        }
        "fetch" => {
            let server = Server { address: "own.example".into(), path: "/RSTest_state.cmd".into(), status: 200, kind: "application/octet-stream".into(), text: STATE.replace('\n', "\r\n"), file: String::new() };
            let done = place.open("http://own.example/RSTest_state.cmd", Options { traffic: Traffic { servers: vec![server], ..Traffic::default() }, fetches: true, ..options(Network::Simulated, 30, "") })?;
            check(place.text(&done, "RSTest_state.txt").as_deref().map(str::trim) == Some("clean"), "the file behind the link did not run")
        }
        "stop" => {
            let live = Live::default();
            let done = thread::scope(|scope| {
                scope.spawn(|| {
                    let begun = Instant::now();
                    while live.now().1.seconds < 3 && begun.elapsed() < Duration::from_secs(120) {
                        thread::sleep(Duration::from_millis(100));
                    }
                    live.stop();
                });
                place.run("RSTest_Sample.exe", &sample(), options(Network::Off, 60, "wait"), &live)
            })?;
            check(done.1.ended == "Stopped", done.1.ended.clone())
        }
        _ => Err("unknown".into()),
    }
}

#[test]
#[ignore = "needs Hyper-V and administrator rights: scripts/test-machine.ps1"]
fn the_real_machine_works() {
    let place = Place::new();
    let mut failed = vec![];
    for name in ask("RSTEST_STEPS").split(',') {
        println!("{name} …");
        let begun = Instant::now();
        let is_over = std::sync::atomic::AtomicBool::new(false);
        let result = thread::scope(|scope| {
            // What a person sees meanwhile.
            scope.spawn(|| {
                let mut last = (0, String::new());
                while !is_over.load(std::sync::atomic::Ordering::Relaxed) {
                    let now = place.machines.making();
                    if now.is_busy && (last.0 != now.percent || last.1 != now.step) {
                        println!("  {:>5} s {:>3} % {}: {}", now.seconds, now.percent, now.step, now.detail);
                        last = (now.percent, now.step);
                    }
                    thread::sleep(Duration::from_secs(1));
                }
            });
            let result = step(&place, name);
            is_over.store(true, std::sync::atomic::Ordering::Relaxed);
            result
        });
        println!("{name}: {} in {:?}", result.as_ref().map_or_else(|why| format!("FAILED: {why}"), |()| "ok".into()), begun.elapsed());
        if let Err(why) = result {
            failed.push(format!("{name}: {why}"));
            if name == "make" || name == "update" {
                break;
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}
