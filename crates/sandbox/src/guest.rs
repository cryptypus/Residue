//! Runs inside the machine: starts the file, watches it, and hands everything over in the end.

use std::{
    fs, io,
    net::Ipv4Addr,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    time::{Duration, Instant},
};

use residue_core::activity::Contact;
use residue_engine::{Setup, recording::{Recording, Recordings}, rulebook::Rulebook, sandboxed::{Protocol, Request}, timeline::Timeline, watching::Watching};
use residue_platform::desktop::{self, Hands, Picture};

use crate::{
    bait::{self, Garden},
    clicker::Clicker,
    net::{Authority, Net, Outside, Policy, Wire, World},
    words::{Also, REGIONS, Touched, Dropped, Ears, HeldEnding, Job, Mouth, Network, Options, Place, Run, Shot, State, ToGuest, ToHost, VERSION, send_file},
};

/// What the network of the machine is made of. It is there before the first run.
pub struct Cable {
    pub wire: Box<dyn Wire>,
    /// The address of the machine on it.
    pub own: Ipv4Addr,
    pub authority: Option<Authority>,
    /// Finds the way to the real internet, when it is asked for.
    pub outside: fn() -> io::Result<Arc<dyn Outside>>,
}

/// The machine, or a place that is like it in tests.
pub struct Inside {
    pub setup: Setup,
    /// Where the probes are.
    pub probes: PathBuf,
    /// Where files are put and started.
    pub files: PathBuf,
    /// The folder of the user, for planted files.
    pub home: PathBuf,
    /// The whole screen belongs to it. Otherwise only windows of the file are looked at.
    pub is_machine: bool,
    /// Or why there is none.
    pub cable: Mutex<Result<Cable, String>>,
}

const NAME: &str = "sample";
const MOST_SHOTS: usize = 80;
/// The longest timed run; 0 means no limit.
pub const MOST_SECONDS: u32 = 3600;

/// A name without anything that a command line or a folder could take for something else.
fn clean(name: &str) -> String {
    let name: String = name.chars().filter(|letter| letter.is_alphanumeric() || " ._-()[]+".contains(*letter)).take(120).collect();
    let name = name.trim_matches([' ', '.']).to_owned();
    if name.is_empty() { "sample".into() } else { name }
}

/// Files without an ending that says what they are get one.
fn named(name: &str, bytes: &[u8]) -> String {
    let name = clean(name);
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_lowercase()).unwrap_or_default();
    let header = bytes.get(0x3c..0x40).and_then(|at| usize::try_from(u32::from_le_bytes(at.try_into().ok()?)).ok()).filter(|_| bytes.starts_with(b"MZ"));
    let flags = header.and_then(|at| bytes.get(at..at.checked_add(24)?)).filter(|header| header.starts_with(b"PE\0\0")).map(|header| u16::from_le_bytes([header[22], header[23]]));
    match (flags, ending.as_str()) {
        (Some(flags), ending) if flags & 0x2000 == 0 && ending != "exe" => format!("{name}.exe"),
        (Some(flags), ending) if flags & 0x2000 != 0 && !matches!(ending, "dll" | "ocx" | "cpl") => format!("{name}.dll"),
        _ => name,
    }
}

/// The program that opens a file, and its words.
fn command(file: &Path, words: &str, windows: &str) -> (String, String) {
    let path = file.display();
    let system = |name: &str| format!(r"{windows}\System32\{name}");
    let ending = file.extension().map(|ending| ending.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        "exe" => (path.to_string(), words.to_owned()),
        "msi" => (system("msiexec.exe"), format!("/i \"{path}\" {words}")),
        "dll" | "ocx" | "cpl" => (system("rundll32.exe"), format!("\"{path}\",{}", if words.is_empty() { "#1" } else { words })),
        "ps1" => (system(r"WindowsPowerShell\v1.0\powershell.exe"), format!("-NoProfile -ExecutionPolicy Bypass -File \"{path}\" {words}")),
        "js" | "jse" | "vbs" | "vbe" | "wsf" | "wsh" => (system("wscript.exe"), format!("\"{path}\" {words}")),
        "bat" | "cmd" => (system("cmd.exe"), format!("/c \"\"{path}\" {words}\"")),
        "hta" => (system("mshta.exe"), format!("\"{path}\" {words}")),
        // Whatever Windows has for it.
        _ => (system("cmd.exe"), format!("/c start \"\" /wait \"{path}\"")),
    }
}

/// The browser, or whatever opens a link.
fn browser(link: &str, windows: &str) -> (String, String) {
    let found = ["ProgramFiles(x86)", "ProgramFiles"].iter().filter_map(std::env::var_os).map(|folder| PathBuf::from(folder).join(r"Microsoft\Edge\Application\msedge.exe")).find(|file| file.is_file());
    match found {
        // Without a real graphics card and with background updaters off, Edge opens the page right away.
        Some(edge) => (edge.to_string_lossy().into_owned(), format!("--no-first-run --no-default-browser-check --disable-sync --hide-crash-restore-bubble --disable-gpu --disable-background-networking --disable-component-update --disable-extensions --no-service-autorun --new-window \"{link}\"")),
        None => (format!(r"{windows}\explorer.exe"), format!("\"{link}\"")),
    }
}

fn host_of_link(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.rsplit_once('@').map_or(host, |(_, host)| host).split(':').next().unwrap_or_default().trim_end_matches('.').to_lowercase()
}

/// The name of what is behind a link.
fn name_in(link: &str) -> String {
    let path = link.split(['?', '#']).next().unwrap_or(link).split_once("://").map_or("", |(_, rest)| rest);
    path.split('/').skip(1).last().filter(|name| !name.is_empty()).unwrap_or("download").to_owned()
}

/// Loads it the way a browser would ask for it, over the network of the machine.
fn fetch(link: &str, to: &Path, windows: &str) -> io::Result<()> {
    const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
    let mut command = std::process::Command::new(format!(r"{windows}\System32\curl.exe"));
    command.args(["--silent", "--show-error", "--fail", "--location", "--max-time", "120", "--max-filesize", "536870912", "--proto", "=http,https", "--proto-redir", "=http,https", "-A", AGENT, "-o"]).arg(to).arg("--url").arg(link);
    residue_platform::system::quietly(&mut command, "", Duration::from_secs(130), |_| {}).map_err(|error| io::Error::other(format!("The link gave no file: {error}")))
}

/// Makes the machine seem to be somewhere else. Only in there.
fn move_to(region: &str) -> io::Result<()> {
    const MOVE: &str = "Set-Culture $env:RESIDUE_NAME; Set-WinHomeLocation -GeoId ([int]$env:RESIDUE_GEO); Set-TimeZone -Id $env:RESIDUE_ZONE; Set-ItemProperty 'HKCU:\\Control Panel\\International\\User Profile' Languages ([string[]]$env:RESIDUE_NAME) -Type MultiString";
    let (name, geo, zone) = REGIONS.iter().find(|(name, ..)| *name == region).ok_or_else(|| io::Error::other("This region is not known"))?;
    residue_platform::system::script(MOVE, &[("RESIDUE_NAME", name), ("RESIDUE_GEO", &geo.to_string()), ("RESIDUE_ZONE", zone)], Duration::from_secs(120), |_| {})
}

/// Windows needs a moment before it believes in a network that has just come. A file that began earlier would only see errors.
fn is_online() -> bool {
    const PATIENCE: Duration = Duration::from_secs(15);
    let (sender, answers) = channel();
    let begun = Instant::now();
    // One question may take longer than all of our patience.
    std::thread::spawn(move || while begun.elapsed() < PATIENCE {
        if std::net::ToSocketAddrs::to_socket_addrs(&("www.msftconnecttest.com", 80)).is_ok_and(|mut found| found.next().is_some()) {
            let _ = sender.send(());
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    });
    answers.recv_timeout(PATIENCE).is_ok()
}

/// Speaks for several threads.
#[derive(Clone)]
struct Voice(Arc<Mutex<Mouth>>);

impl Voice {
    fn say(&self, words: &ToHost) -> io::Result<()> {
        self.0.lock().map_err(|_| io::Error::other("The line is broken"))?.say(words)
    }
}

/// Reads this machine before anything runs in it. That takes a while, so it is done once and kept in the state that is always gone back to.
pub fn prepare(setup: &Setup) -> io::Result<Recording> {
    let recordings = Recordings::new(setup);
    // One from before an update would make everything that Windows did since look new.
    for old in recordings.list()?.iter().filter(|recording| recording.finished.is_none()) {
        recordings.forget(&old.id)?;
    }
    recordings.start(NAME)
}

/// Serves one job to its end.
pub fn serve(mut ears: Ears, mouth: Mouth, inside: &Inside, before: &Recording) -> io::Result<()> {
    let voice = Voice(Arc::new(Mutex::new(mouth)));
    voice.say(&ToHost::Ready(VERSION, about_windows()))?;
    let (sender, orders) = channel();
    std::thread::spawn(move || while let Ok(order) = ears.hear::<ToGuest>() {
        if sender.send(order).is_err() {
            break;
        }
    });
    let result = work(&orders, &voice, inside, before);
    if let Err(error) = &result {
        voice.say(&ToHost::Failed(error.to_string()))?;
    } else {
        voice.say(&ToHost::Done)?;
    }
    // The line may only end after everything has arrived.
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        match orders.recv_timeout(Duration::from_secs(1)) {
            Ok(ToGuest::Bye) | Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
    result
}

fn about_windows() -> String {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name| residue_platform::registry::text(key, name).unwrap_or_default();
    format!("{} {}", text("ProductName"), text("CurrentBuild"))
}

fn gone<T>(_: T) -> io::Error {
    io::Error::other("The line is broken")
}

fn work(orders: &Receiver<ToGuest>, voice: &Voice, inside: &Inside, before: &Recording) -> io::Result<()> {
    let (mut job, mut bytes) = (None::<Job>, Vec::new());
    let (mut also, mut others) = (None, std::collections::HashMap::<Also, Vec<u8>>::new());
    let rules = inside.setup.data.join("rules");
    loop {
        match orders.recv().map_err(gone)? {
            ToGuest::Job(new) => job = Some(*new),
            ToGuest::Also(next) => {
                others.entry(next).or_default();
                also = Some(next);
            }
            ToGuest::Sample(piece) => match also {
                Some(also) => others.entry(also).or_default().extend(piece),
                None => bytes.extend(piece),
            },
            ToGuest::Rules(name, text) => {
                fs::create_dir_all(&rules)?;
                fs::write(rules.join(format!("{}.yar", clean(&name.replace(['\\', '/'], " ")))), text)?;
            }
            ToGuest::Go => break,
            ToGuest::Stop | ToGuest::Bye => return Err(io::Error::other("Stopped")),
            _ => {}
        }
    }
    let job = job.ok_or_else(|| io::Error::other("There is no file"))?;
    let options = &job.options;
    let mut run = Run::default();
    // Before jumping the clock, so overdue Windows tasks do not stall PowerShell.
    if inside.is_machine && !options.region.is_empty() && let Err(error) = move_to(&options.region) {
        run.gaps.push(format!("The region stayed as it was: {error}"));
    }
    if inside.is_machine {
        let _ = residue_platform::system::set_clock(job.now);
    }
    fs::create_dir_all(&inside.files)?;
    let mut garden = Garden::default();
    for bait in &options.baits {
        garden.plant(&inside.home, *bait)?;
    }
    for (place, own) in options.own.iter().enumerate() {
        let name = Path::new(&own.file).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let to = if own.to.trim().is_empty() { inside.files.join(&name) } else { bait::place(&inside.home, &own.to, &name) };
        // Tests stay in their own folder.
        if !inside.is_machine && !to.starts_with(&inside.home) && !to.starts_with(&inside.files) {
            return Err(io::Error::other("Tests only plant files in their own folder"));
        }
        garden.add(to, &others.remove(&Also::Own(place)).unwrap_or_default()).map_err(|error| io::Error::other(format!("{name} could not be put into the machine: {error}")))?;
    }

    let recordings = Recordings::new(&inside.setup);
    let steps = recordings.timeline_folder(&before.id)?;
    let folder = steps.parent().unwrap_or(&steps).to_owned();
    let packets = folder.join("packets.pcapng");
    let bodies: Vec<Option<Vec<u8>>> = (0..options.traffic.servers.len()).map(|place| others.remove(&Also::Server(place))).collect();
    let marks = garden.planted.iter().filter_map(|planted| planted.mark.clone()).collect();
    let policy = Policy::new(&options.traffic, &bodies, marks).map_err(io::Error::other)?;
    let mut net = match plug_in(inside, options, &packets, policy) {
        Ok(net) => net,
        Err(error) => {
            run.gaps.push(format!("There was no network: {error}"));
            None
        }
    };
    // With names or places blocked, even this question may go unanswered.
    if net.is_some() && inside.is_machine && !is_online() && options.traffic.block.is_empty() {
        run.gaps.push("Windows did not use the network before the file began".into());
    }
    // The file is only there once the network is, because it may come from there.
    let link = job.link.as_deref().filter(|_| inside.is_machine);
    let file = match link {
        Some(link) => inside.files.join(named(&name_in(link), &[])),
        None => inside.files.join(named(&job.name, &bytes)),
    };
    let is_browser = link.is_some() && !options.fetches;
    let opened_host = link.filter(|_| is_browser).map(host_of_link);
    let (program, words) = match link {
        Some(link) if !options.fetches => browser(link, &inside.setup.windows),
        Some(link) => {
            if let Some(net) = &mut net {
                net.begins(false);
            }
            fetch(link, &file, &inside.setup.windows)?;
            let mut begin = Vec::new();
            io::Read::read_to_end(&mut io::Read::take(fs::File::open(&file)?, 1 << 20), &mut begin)?;
            let right = inside.files.join(named(&name_in(link), &begin));
            if right != file {
                fs::rename(&file, &right)?;
            }
            command(&right, &options.words, &inside.setup.windows)
        }
        None => {
            fs::write(&file, &bytes)?;
            command(&file, &options.words, &inside.setup.windows)
        }
    };
    drop(bytes);
    let watching = Watching::new(&inside.setup, &inside.probes);
    let begun = Instant::now();
    if !(link.is_some() && options.fetches) && let Some(net) = &mut net {
        net.begins(false);
    }
    let opened = if is_browser { program.clone() } else { file.to_string_lossy().into_owned() };
    watching.open(NAME, &opened, &program, &words, &steps)?;

    let mut look = Look { voice, inside, watching: &watching, folder: folder.join("screens"), clicker: Clicker::default(), hands: Hands::new().inspect_err(|error| run.gaps.push(format!("Nothing was pressed: {error}"))).ok(), begun, kept: None, sent: None, shots: vec![], clicks: 0 };
    fs::create_dir_all(&look.folder)?;
    run.ended = look.on(orders, options, net.as_ref());
    run.seconds = begun.elapsed().as_secs() as u32;
    run.shots = std::mem::take(&mut look.shots);
    voice.say(&ToHost::Closing)?;

    // Putting everything together takes a while. The other side should know that we are still here.
    let is_over = Arc::new(AtomicBool::new(false));
    let beat = std::thread::spawn({
        let (voice, is_over) = (voice.clone(), Arc::clone(&is_over));
        move || while !is_over.load(Relaxed) {
            let _ = voice.say(&ToHost::Closing);
            std::thread::park_timeout(Duration::from_secs(5));
        }
    });
    let result = hand_over(&watching, &recordings, net, before, &file, &garden, &folder, run, voice, inside, opened_host.as_deref());
    is_over.store(true, Relaxed);
    beat.thread().unpark();
    let _ = beat.join();
    result
}

fn plug_in(inside: &Inside, options: &Options, packets: &Path, policy: Policy) -> io::Result<Option<Net>> {
    if options.network == Network::Off {
        return Ok(None);
    }
    let cable = std::mem::replace(&mut *inside.cable.lock().map_err(gone)?, Err("It was already used".into())).map_err(io::Error::other)?;
    let world = if options.network == Network::Real { World::Real((cable.outside)()?) } else { World::Pretend };
    Net::start(cable.wire, cable.own, world, cable.authority.filter(|_| options.opens_https), packets, policy).map(Some)
}

struct Look<'a> {
    voice: &'a Voice,
    inside: &'a Inside,
    watching: &'a Watching,
    folder: PathBuf,
    clicker: Clicker,
    hands: Option<Hands>,
    begun: Instant,
    /// The last picture that was kept, and the last that was sent.
    kept: Option<Picture>,
    sent: Option<Vec<u8>>,
    shots: Vec<Shot>,
    clicks: usize,
}

impl Look<'_> {
    /// Until somebody or the time ends it. Says what. That the program has ended is only told.
    fn on(&mut self, orders: &Receiver<ToGuest>, options: &Options, net: Option<&Net>) -> String {
        /// Some start the next program a little later.
        const AFTER: Duration = Duration::from_secs(5);
        let mut over: Option<Instant> = None;
        let mut has_ended = false;
        let mut next = Instant::now();
        let mut most = options.seconds;
        loop {
            match orders.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(ToGuest::Stop) => return if has_ended { "Everything had ended" } else { "Stopped" }.into(),
                Err(RecvTimeoutError::Disconnected) => return "The line was cut".into(),
                Ok(ToGuest::Longer(seconds)) => most = if seconds == 0 || most == 0 { 0 } else { most.saturating_add(seconds) },
                Ok(order) if self.inside.is_machine => match order {
                    ToGuest::Move { x, y } => desktop::point(x, y),
                    ToGuest::Click { x, y, is_right } => desktop::click(x, y, is_right),
                    ToGuest::Double { x, y } => (0..2).for_each(|_| desktop::click(x, y, false)),
                    ToGuest::Scroll { x, y, by } => desktop::scroll(x, y, by),
                    ToGuest::Key(code) => desktop::press(code),
                    ToGuest::Keys(codes) => desktop::chord(&codes[..codes.len().min(5)]),
                    ToGuest::Text(text) => desktop::write(&text),
                    _ => {}
                },
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    next = Instant::now() + Duration::from_millis(700);
                    let Some((_, progress)) = self.watching.so_far(NAME) else { return "The watch ended".into() };
                    let running: Vec<u32> = progress.processes.iter().filter(|process| process.exit.is_none() && process.id != 0).map(|process| process.id).collect();
                    let seconds = self.begun.elapsed().as_secs() as u32;
                    over = if progress.is_over { over.or_else(|| Some(Instant::now())) } else { None };
                    has_ended = over.is_some_and(|over| over.elapsed() >= AFTER);
                    let _ = self.voice.say(&ToHost::State(State { seconds, steps: progress.steps, lost: progress.lost, processes: progress.processes.len(), requests: net.map_or(0, Net::so_far), clicks: self.clicks, has_ended }));
                    let windows = desktop::windows_of(&running);
                    self.picture(&windows);
                    if options.clicks {
                        self.click(&windows);
                    }
                    if most > 0 && seconds >= most {
                        return "The time was up".into();
                    }
                }
            }
        }
    }

    fn picture(&mut self, windows: &[isize]) {
        let Some(picture) = (if self.inside.is_machine { desktop::screen() } else { windows.first().and_then(|window| desktop::window(*window)) }) else { return };
        let Some(bytes) = png(&picture) else { return };
        if self.sent.as_ref() != Some(&bytes) {
            let _ = self.voice.say(&ToHost::Screen(bytes.clone()));
            if self.kept.as_ref().is_none_or(|kept| is_different(kept, &picture)) {
                self.keep(picture, &bytes);
            }
            self.sent = Some(bytes);
        }
    }

    fn keep(&mut self, picture: Picture, bytes: &[u8]) {
        if self.shots.len() < MOST_SHOTS && fs::write(self.folder.join(format!("{}.png", self.shots.len())), bytes).is_ok() {
            self.shots.push(Shot { time: self.begun.elapsed().as_micros() as u64, pressed: None });
            self.kept = Some(picture);
        }
    }

    fn click(&mut self, windows: &[isize]) {
        const MOST: usize = 5;
        let Some(hands) = &self.hands else { return };
        for window in windows.iter().take(MOST) {
            let Ok(buttons) = hands.buttons(*window) else { continue };
            let controls = buttons.all();
            let Some(chosen) = self.clicker.choose(&controls) else { continue };
            if buttons.press(chosen).is_ok() {
                self.clicks += 1;
                let pressed = Some(controls[chosen].name.clone());
                // The picture shows the window as it was. Pages can look so alike that it was not kept yet.
                if let Some(shot) = self.shots.last_mut().filter(|shot| shot.pressed.is_none()) {
                    shot.pressed = pressed;
                } else if let Some(bytes) = &self.sent && self.shots.len() < MOST_SHOTS && fs::write(self.folder.join(format!("{}.png", self.shots.len())), bytes).is_ok() {
                    self.shots.push(Shot { time: self.begun.elapsed().as_micros() as u64, pressed });
                }
                return;
            }
        }
    }
}

fn png(picture: &Picture) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, picture.width, picture.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::Fast);
    encoder.write_header().ok()?.write_image_data(&picture.rgb).ok()?;
    Some(bytes)
}

/// A clock or a cursor alone is no new picture.
fn is_different(one: &Picture, other: &Picture) -> bool {
    if (one.width, one.height) != (other.width, other.height) {
        return true;
    }
    let (one, other) = (one.rgb.as_chunks::<3>().0, other.rgb.as_chunks::<3>().0);
    one.iter().zip(other).filter(|(one, other)| one != other).count() * 100 > one.len()
}

#[expect(clippy::too_many_arguments)]
fn hand_over(watching: &Watching, recordings: &Recordings, net: Option<Net>, before: &Recording, sample: &Path, garden: &Garden, folder: &Path, mut run: Run, voice: &Voice, inside: &Inside, opened_host: Option<&str>) -> io::Result<()> {
    let (activity, _, timeline) = watching.stop(NAME).ok_or_else(|| io::Error::other("The watch ended"))?;
    // Inside the disposable machine, end still-running sample processes so they release locked files.
    if inside.is_machine {
        let alive: Vec<u32> = timeline.processes().iter().filter(|process| process.exit.is_none() && process.id != 0).map(|process| process.id).collect();
        residue_platform::system::end_processes(&alive);
    }
    let mut sent = vec![];
    if let Some(net) = net {
        let caught = net.stop();
        run.requests = caught.requests.into_iter().filter(|request| !is_of_windows(request, &activity.contacts, opened_host)).collect();
        run.gaps.extend(caught.gaps);
        sent = caught.sent;
    }
    run.baits = harvest(garden, &timeline, &sent);
    timeline.tell_sent(run.baits.iter().filter(|bait| bait.acts.iter().any(|act| act == "sent")).map(|bait| bait.path.clone()).collect());
    timeline.save(u64::MAX)?;
    let rulebook = Rulebook::new(&inside.setup);
    rulebook.look_at_files(&timeline);
    rulebook.look_at_memory(&timeline);
    timeline.forget_clues(&garden.planted.iter().filter_map(|planted| fs::read(&planted.path).ok()).filter(|bytes| bytes.len() < 4 << 20).flat_map(|bytes| residue_analyze::extract::clues(&bytes, "")).map(|clue| clue.value).collect());
    let brought: Vec<String> = garden.planted.iter().map(|planted| planted.path.as_path()).chain(garden.made.iter().map(PathBuf::as_path)).chain([sample]).map(|path| path.to_string_lossy().into_owned()).collect();
    recordings.finish_without(&before.id, Some(&activity), Some(&timeline), &brought)?;

    let mut mouth = voice.0.lock().map_err(gone)?;
    let steps = folder.join("timeline");
    for (place, file) in [(Place::Steps, "steps"), (Place::Names, "names"), (Place::Stacks, "stacks"), (Place::Details, "details"), (Place::About, "about.json")] {
        send_file(&mut mouth, place, &steps.join(file))?;
    }
    for (index, held) in timeline.held().iter().enumerate() {
        let ending = HeldEnding::ALL.iter().find(|(_, name)| held.path.ends_with(name)).map_or(HeldEnding::Bin, |(ending, _)| *ending);
        if Path::new(&held.path).is_file() {
            send_file(&mut mouth, Place::Held(index as u32, ending), Path::new(&held.path))?;
        }
    }
    for (place, file) in [(Place::Activity, "activity.json"), (Place::Changes, "changes.json"), (Place::Packets, "packets.pcapng")] {
        if folder.join(file).is_file() {
            send_file(&mut mouth, place, &folder.join(file))?;
        }
    }
    for index in 0..run.shots.len() {
        send_file(&mut mouth, Place::Screen(index as u32), &folder.join("screens").join(format!("{index}.png")))?;
    }
    run.dropped = send_dropped(&mut mouth, &timeline, &mut run.gaps)?;
    let about = folder.join("run.json");
    fs::write(&about, serde_json::to_vec(&run)?)?;
    send_file(&mut mouth, Place::Run, &about)
}

fn matches_place(host: &str, place: &str) -> bool {
    host.strip_suffix(place).is_some_and(|before| before.is_empty() || before.ends_with('.'))
}

/// Windows talks to its maker all the time. That stays in the file with the packets only, unless the sample was seen talking to the same one.
pub fn is_of_windows(request: &Request, contacts: &[Contact], opened_host: Option<&str>) -> bool {
    const PLACES: [&str; 18] = ["mshome.net", "officeapps.live.com", "microsoft.com", "static.microsoft", "windows.com", "windowsupdate.com", "msftconnecttest.com", "msftncsi.com", "login.live.com", "g.live.com", "msn.com", "bing.com", "config.edge.skype.com", "ecs.office.com", "outlook.office.com", "oneclient.sfx.ms", "ocsp.digicert.com", "crl.residue.invalid"];
    // When we opened a link in Edge, Edge's own background services are not the page.
    const BROWSER: [&str; 5] = ["config.edge.skype.com", "edge.microsoft.com", "clients2.google.com", "assets.msn.com", "bing.com"];
    let host = request.host.trim_end_matches('.').to_lowercase();
    if let Some(opened) = opened_host && BROWSER.iter().any(|place| matches_place(&host, place) && !matches_place(opened, place)) {
        return true;
    }
    let is_known = PLACES.iter().any(|place| matches_place(&host, place));
    // Windows tries its name server over a connection too.
    let is_gate = host.is_empty() && request.address == crate::inside::GATE.to_string() && request.port == 53;
    (is_known || is_gate) && !contacts.iter().any(|contact| contact.host.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(&host)) || request.protocol != Protocol::Dns && contact.address == request.address && contact.port == request.port)
}

/// What became of the planted files.
fn harvest(garden: &Garden, timeline: &Timeline, sent: &[String]) -> Vec<Touched> {
    use residue_core::steps::Action::{CreatedFile, DeletedFile, LinkedFile, OpenedFile, ReadFile, RenamedFile, WroteFile};
    let paths: Vec<String> = garden.planted.iter().map(|planted| planted.path.to_string_lossy().into_owned()).collect();
    timeline.touched(&paths).into_iter().zip(&garden.planted).zip(&paths).map(|((steps, planted), path)| {
        let did = |wanted: &[_]| steps.iter().any(|(_, action)| wanted.contains(action));
        let state = planted.is_changed();
        let acts = [
            ("opened", did(&[OpenedFile, LinkedFile]) && !did(&[ReadFile])), ("read", did(&[ReadFile])), ("changed", state == Some(true) || did(&[WroteFile, CreatedFile])), ("gone", state.is_none() || did(&[DeletedFile, RenamedFile])),
            ("sent", planted.mark.as_ref().is_some_and(|mark| sent.contains(mark))),
        ];
        let mut by: Vec<String> = vec![];
        steps.iter().for_each(|(process, _)| if !by.contains(process) { by.push(process.clone()) });
        let kind = planted.kind.map_or("own", |kind| match kind { bait::Bait::Documents => "documents", bait::Bait::Browsers => "browsers", bait::Bait::Wallets => "wallets", bait::Bait::Keys => "keys", bait::Bait::Accounts => "accounts" });
        Touched { path: path.clone(), kind: kind.into(), acts: acts.into_iter().filter(|(_, is_so)| *is_so).map(|(act, _)| act.to_owned()).collect(), by }
    }).collect()
}

fn send_dropped(mouth: &mut Mouth, timeline: &Timeline, gaps: &mut Vec<String>) -> io::Result<Vec<Dropped>> {
    const LARGEST: u64 = 64 << 20;
    const MOST_BYTES: u64 = 512 << 20;
    const MOST_FILES: usize = 1000;
    const MOST_LISTED: usize = 20_000;
    let (mut all, mut left, mut kept) = (Vec::new(), MOST_BYTES, 0);
    let files = timeline.written();
    if files.len() > MOST_LISTED {
        gaps.push(format!("{} more files were written", files.len() - MOST_LISTED));
    }
    for file in files.into_iter().take(MOST_LISTED) {
        let Ok(size) = fs::metadata(&file).map(|about| about.len()) else { continue };
        let fits = size <= LARGEST.min(left) && kept < MOST_FILES;
        // One that is still in use may not open. It is listed all the same.
        let is_kept = fits && fs::File::open(&file).is_ok();
        if is_kept {
            send_file(mouth, Place::Dropped(all.len() as u32), &file)?;
            (left, kept) = (left - size, kept + 1);
        }
        all.push(Dropped { path: file.to_string_lossy().into_owned(), size, is_kept });
    }
    let missing = all.iter().filter(|file| !file.is_kept).count();
    if missing > 0 {
        gaps.push(format!("{missing} written files were too large, too many or in use"));
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_windows_asks_its_maker_is_not_the_sample() {
        let ask = |protocol, host: &str, address: &str, port| Request { time: 0, protocol, host: host.into(), address: address.into(), port, method: String::new(), url: String::new(), agent: String::new(), status: None, sent: 0, received: 0, note: String::new(), kind: String::new(), asked: vec![], answered: vec![], fingerprint: String::new() };
        let contact = |host: Option<&str>, address: &str, port| Contact { host: host.map(Into::into), address: address.into(), port, protocol: "TCP".into(), sent: 1, received: 1 };
        for (protocol, host, address, port) in [(Protocol::Dns, "www.msftconnecttest.com", "10.77.0.1", 53), (Protocol::Dns, "_ldap._tcp.dc._msdcs.mshome.net", "10.77.0.1", 53), (Protocol::Https, "odc.officeapps.live.com", "52.1.1.1", 443), (Protocol::Https, "login.live.com", "40.1.1.1", 443), (Protocol::Dns, "g.live.com", "10.77.0.1", 53), (Protocol::Dns, "outlook.office.com", "10.77.0.1", 53), (Protocol::Dns, "oneclient.sfx.ms", "10.77.0.1", 53), (Protocol::Tls, "V20.events.data.microsoft.com.", "1.1.1.1", 443), (Protocol::Tcp, "", "10.77.0.1", 53)] {
            assert!(is_of_windows(&ask(protocol, host, address, port), &[], None), "{host}");
        }
        for (host, address) in [("example.com", "9.9.9.9"), ("notmicrosoft.com", "9.9.9.9"), ("microsoft.com.evil.example", "9.9.9.9"), ("onedrive.live.com", "9.9.9.9"), ("", "192.168.1.1")] {
            assert!(!is_of_windows(&ask(Protocol::Https, host, address, 443), &[], None), "{host}");
        }
        // The sample may misuse the same places.
        let mail = ask(Protocol::Https, "graph.microsoft.com", "20.1.1.1", 443);
        assert!(!is_of_windows(&mail, &[contact(Some("Graph.microsoft.com"), "20.9.9.9", 443)], None) && !is_of_windows(&mail, &[contact(None, "20.1.1.1", 443)], None));
        // Everybody asks for names at the same address.
        assert!(is_of_windows(&ask(Protocol::Dns, "www.msftconnecttest.com", "10.77.0.1", 53), &[contact(None, "10.77.0.1", 53)], None));
        // Edge's own background services are left out when opening another site, unless that site itself was opened.
        let edge = ask(Protocol::Https, "edge.microsoft.com", "198.18.1.10", 443);
        let bing = ask(Protocol::Https, "www.bing.com", "198.18.1.20", 443);
        assert!(is_of_windows(&edge, &[contact(None, "198.18.1.10", 443)], Some("example.com")));
        assert!(is_of_windows(&bing, &[contact(None, "198.18.1.20", 443)], Some("example.com")));
        assert!(!is_of_windows(&bing, &[contact(None, "198.18.1.20", 443)], Some("www.bing.com")));
    }

    #[test]
    fn every_kind_of_file_has_its_program() {
        let open = |name: &str, words: &str| command(&Path::new(r"C:\S").join(name), words, r"C:\Windows");
        assert_eq!(open("a.exe", "/S"), (r"C:\S\a.exe".into(), "/S".into()));
        assert_eq!(open("a.msi", ""), (r"C:\Windows\System32\msiexec.exe".into(), r#"/i "C:\S\a.msi" "#.into()));
        assert_eq!(open("a.DLL", "").1, r#""C:\S\a.DLL",#1"#);
        assert_eq!(open("a b.bat", "x").1, r#"/c ""C:\S\a b.bat" x""#);
        assert!(open("a.js", "").0.ends_with("wscript.exe") && open("a.pdf", "").1.contains("start"));
    }

    #[test]
    fn names_are_harmless() {
        assert_eq!(clean(r#"..\..\a"&b%c%.exe"#), "ab c .exe".replace(' ', ""));
        assert_eq!(clean("..."), "sample");
        let mut program = vec![0; 100];
        program[..2].copy_from_slice(b"MZ");
        program[0x3c] = 0x40;
        program[0x40..0x44].copy_from_slice(b"PE\0\0");
        assert_eq!(named("0a1b2c", &program), "0a1b2c.exe");
        program[0x40 + 23] = 0x20;
        assert_eq!((named("x.bin", &program), named("x.dll", &program)), ("x.bin.dll".into(), "x.dll".into()));
        // An address that leads out of the file.
        program[0x3c..0x40].copy_from_slice(&[0xff; 4]);
        assert_eq!(named("x", &program), "x");
    }
}
