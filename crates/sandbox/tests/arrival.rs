//! Loading an image in the background, from a server of this test. Nothing is asked of Microsoft here.

use std::{fs, io::{BufRead, BufReader, Write}, net::{TcpListener, TcpStream}, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}}, time::{Duration, Instant}};

use residue_engine::Setup;
use residue_sandbox::{arrival::{Arrival, Origin, Step}, machine::Machines};

const SIZE: usize = 6 << 20;

fn image(kind: u8) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..SIZE).map(|place| (place / 7 % 251) as u8 ^ kind).collect();
    bytes[0x8001..0x8006].copy_from_slice(b"CD001");
    bytes
}

struct Server {
    link: String,
    asked: Arc<AtomicUsize>,
    /// Sends slowly, so that there is time to stop it.
    is_slow: Arc<AtomicBool>,
}

/// Breaks off in the middle of every first answer, and can go on from anywhere.
fn serve(bytes: Vec<u8>, breaks: usize) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let server = Server { link: format!("http://{}/go", listener.local_addr().unwrap()), asked: Arc::default(), is_slow: Arc::default() };
    let (asked, is_slow) = (Arc::clone(&server.asked), Arc::clone(&server.is_slow));
    std::thread::spawn(move || for stream in listener.incoming().flatten() {
        let _ = answer(stream, &bytes, &asked, breaks, &is_slow);
    });
    server
}

fn answer(mut stream: TcpStream, bytes: &[u8], asked: &AtomicUsize, breaks: usize, is_slow: &AtomicBool) -> std::io::Result<()> {
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let first = lines.next().transpose()?.unwrap_or_default();
    let mut from = 0;
    for line in lines.map_while(Result::ok).take_while(|line| !line.is_empty()) {
        if let Some(range) = line.to_lowercase().strip_prefix("range: bytes=") {
            from = range.trim_end_matches('-').parse().unwrap_or(0);
        }
    }
    if first.contains("/go") {
        return write!(stream, "HTTP/1.1 302 Found\r\nLocation: /windows.iso\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    write!(stream, "HTTP/1.1 {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{}Connection: close\r\n\r\n", if from > 0 { "206 Partial Content" } else { "200 OK" }, bytes.len() - from, if from > 0 { format!("Content-Range: bytes {from}-{}/{}\r\n", bytes.len() - 1, bytes.len()) } else { String::new() })?;
    if first.starts_with("HEAD") {
        return Ok(());
    }
    let turn = asked.fetch_add(1, Ordering::SeqCst);
    let end = if turn < breaks { from + (bytes.len() - from) / 2 } else { bytes.len() };
    for piece in bytes[from..end].chunks(64 << 10) {
        stream.write_all(piece)?;
        if is_slow.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(60));
        }
    }
    Ok(())
}

struct Place {
    setup: Setup,
    folder: std::path::PathBuf,
}

impl Place {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("RSTest_Arrival_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self { setup: Setup { data: folder.join("data"), windows: std::env::var("SystemRoot").unwrap(), folders: vec![], keys: vec![], only_tests: true }, folder }
    }

    fn arrival(&self, server: &Server) -> Arrival {
        Arrival::new(&self.setup, Origin { link: server.link.clone(), is_test: true })
    }

    /// Nothing that a machine could be made with.
    fn machines(&self) -> Machines {
        fn nobody(_: &Setup) -> std::io::Result<(residue_sandbox::words::Ears, residue_sandbox::words::Mouth)> {
            Err(std::io::ErrorKind::Unsupported.into())
        }
        Machines::new(&self.setup, &self.folder, Some(nobody))
    }

    fn target(&self) -> String {
        self.folder.join("Machine").to_string_lossy().into_owned()
    }

    fn image(&self) -> std::path::PathBuf {
        self.folder.join("Machine download").join("windows.iso")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[test]
fn it_goes_on_after_it_breaks_off() {
    let (place, server) = (Place::new("breaks"), serve(image(0), 2));
    let arrival = place.arrival(&server);
    assert_eq!(arrival.now().step, Step::None);
    arrival.plan_for(None, &place.target()).unwrap();
    arrival.go_on(&place.machines());
    let now = arrival.now();
    assert_eq!((now.step, now.done, now.all, now.error.clone()), (Step::Ready, SIZE as u64, SIZE as u64, None), "{now:?}");
    assert!(fs::read(place.image()).unwrap() == image(0), "every byte is right");
    assert_eq!(server.asked.load(Ordering::SeqCst), 3, "it did not begin again");
    // Residue starts again. Nothing is loaded twice.
    let again = place.arrival(&server);
    assert_eq!(again.now().step, Step::Ready);
    again.go_on(&place.machines());
    assert_eq!(server.asked.load(Ordering::SeqCst), 3);
    again.cancel().unwrap();
    assert!(!place.image().exists() && !place.image().parent().unwrap().exists() && place.arrival(&server).now().step == Step::None);
}

#[test]
fn it_can_be_stopped_and_goes_on_later() {
    let (place, server) = (Place::new("stops"), serve(image(1), 0));
    server.is_slow.store(true, Ordering::SeqCst);
    let arrival = place.arrival(&server);
    arrival.plan_for(None, &place.target()).unwrap();
    let machines = place.machines();
    std::thread::scope(|scope| {
        scope.spawn(|| arrival.go_on(&machines));
        let since = Instant::now();
        while arrival.now().done < 300_000 && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        arrival.pause().unwrap();
        arrival.stop();
    });
    let part = place.image().with_extension("part");
    let half = fs::metadata(&part).unwrap().len();
    assert!(half > 0 && half < SIZE as u64 && arrival.now().step == Step::Paused);
    // A paused one stays where it is, also after Residue starts again.
    let again = place.arrival(&server);
    again.go_on(&machines);
    assert_eq!((again.now().step, fs::metadata(&part).unwrap().len()), (Step::Paused, half));
    server.is_slow.store(false, Ordering::SeqCst);
    again.resume().unwrap();
    again.go_on(&machines);
    assert!(again.now().step == Step::Ready && fs::read(place.image()).unwrap() == image(1));
}

#[test]
fn going_on_right_after_a_pause_works() {
    let (place, server) = (Place::new("quick"), serve(image(2), 0));
    server.is_slow.store(true, Ordering::SeqCst);
    let arrival = place.arrival(&server);
    arrival.plan_for(None, &place.target()).unwrap();
    let machines = place.machines();
    std::thread::scope(|scope| {
        scope.spawn(|| arrival.go_on(&machines));
        let since = Instant::now();
        while arrival.now().done < 300_000 && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        // Without waiting for the first one to end.
        arrival.pause().unwrap();
        arrival.resume().unwrap();
        // Whoever looks now sees that it goes on, and is not told otherwise by the first one.
        assert_eq!(arrival.now().step, Step::Loading);
        scope.spawn(|| arrival.go_on(&machines));
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(400) {
            assert_ne!(arrival.now().step, Step::Paused);
            std::thread::sleep(Duration::from_millis(5));
        }
        server.is_slow.store(false, Ordering::SeqCst);
    });
    assert!(arrival.now().step == Step::Ready && fs::read(place.image()).unwrap() == image(2), "{:?}", arrival.now());
}

#[test]
fn what_is_no_image_is_thrown_away() {
    let place = Place::new("wrong");
    let server = serve(vec![b'x'; 100_000], 0);
    let arrival = place.arrival(&server);
    arrival.plan_for(None, &place.target()).unwrap();
    arrival.go_on(&place.machines());
    let now = arrival.now();
    assert!(now.step == Step::Failed && now.error.as_ref().unwrap().contains("no Windows image") && !place.image().exists(), "{now:?}");
}

#[test]
fn only_what_is_possible_is_planned() {
    let (place, server) = (Place::new("plans"), serve(image(0), 0));
    let arrival = place.arrival(&server);
    fs::create_dir_all(place.folder.join("full/x")).unwrap();
    let mine = place.folder.join("mine.iso");
    fs::write(&mine, image(0)).unwrap();
    assert!(arrival.plan_for(None, r"\\server\share").is_err() && arrival.plan_for(None, "here").is_err());
    assert!(arrival.plan_for(None, &place.folder.join("full").to_string_lossy()).is_err(), "a folder with something in it");
    assert!(arrival.plan_for(Some(r"C:\nothing.iso"), &place.target()).is_err());
    arrival.plan_for(Some(&mine.to_string_lossy()), &place.target()).unwrap();
    arrival.go_on(&place.machines());
    assert_eq!(arrival.now().step, Step::Ready);
    arrival.cancel().unwrap();
    assert!(mine.exists() && server.asked.load(Ordering::SeqCst) == 0, "an own image stays");
}
