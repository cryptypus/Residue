//! This PC's side of a run. Nothing that comes from the machine is believed: files have fixed places, sizes have limits, and what cannot be read is left out.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::SystemTime,
};

use residue_engine::{Setup, recording::{Recording, Recordings, Sandboxed}};
use residue_platform::files::free_space;
use serde::Serialize;
use ts_rs::TS;

use crate::net::{Answers, Policy};
use crate::words::{Also, Ears, HeldEnding, Job, Network, Options, REGIONS, Mouth, PIECE, Place, Run, State, ToGuest, ToHost, VERSION};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, rename = "RunStage")]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// Another file is in the machine.
    Waiting,
    /// The machine goes back to its clean state and starts.
    #[default]
    Preparing,
    Running,
    /// Everything is put together and brought here.
    Closing,
    Over,
}

#[derive(Default)]
struct Told {
    stage: Stage,
    state: State,
    screen: Option<Arc<Vec<u8>>>,
    /// Counts the pictures.
    number: usize,
}

/// What a window can see of a run, and how it can take part.
#[derive(Default)]
pub struct Live {
    told: Mutex<Told>,
    mouth: Mutex<Option<Mouth>>,
    is_stopped: std::sync::atomic::AtomicBool,
}

impl Live {
    pub fn now(&self) -> (Stage, State, usize) {
        self.told.lock().map(|told| (told.stage, told.state.clone(), told.number)).unwrap_or_default()
    }

    /// The last picture of the screen, as PNG.
    pub fn screen(&self) -> Option<Arc<Vec<u8>>> {
        self.told.lock().ok()?.screen.clone()
    }

    fn change(&self, change: impl FnOnce(&mut Told)) {
        if let Ok(mut told) = self.told.lock() {
            change(&mut told);
        }
    }

    pub(crate) fn turn_to(&self, stage: Stage) {
        self.change(|told| told.stage = stage);
    }

    pub fn order(&self, order: &ToGuest) -> io::Result<()> {
        match self.mouth.lock().ok().as_mut().and_then(|mouth| mouth.as_mut()) {
            Some(mouth) => mouth.say(order),
            None => Err(io::Error::other("The machine is not running")),
        }
    }

    /// Ends the run early. What was seen until then is kept. Before it has begun, nothing is.
    pub fn stop(&self) {
        self.is_stopped.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = self.order(&ToGuest::Stop);
    }

    pub fn is_stopped(&self) -> bool {
        self.is_stopped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// The file or link to run, and everything that says how.
pub struct Sample<'a> {
    pub name: String,
    /// Not looked at if there is a link.
    pub file: &'a Path,
    pub link: Option<String>,
    pub sha256: String,
    pub options: crate::words::Options,
    /// YARA rules: names and texts.
    pub rules: &'a [(String, String)],
    /// "Hyper-V" or "Windows Sandbox"
    pub machine: String,
}

/// Of each file that goes along.
const MOST_ALONG: u64 = 512 << 20;

/// Whether all of it can be done. Asked before a machine starts, because that takes a while.
pub fn check(options: &Options, link: Option<&str>) -> io::Result<()> {
    let wrong = |why: String| io::Error::new(io::ErrorKind::InvalidInput, why);
    Policy::new(&options.traffic, &[], vec![]).map_err(wrong)?;
    if options.seconds != 0 && !(5..=crate::guest::MOST_SECONDS).contains(&options.seconds) {
        return Err(wrong("A run takes from 5 seconds to an hour, or has no limit".into()));
    }
    if !options.region.is_empty() && !REGIONS.iter().any(|(name, ..)| *name == options.region) {
        return Err(wrong("This region is not known".into()));
    }
    if let Some(link) = link {
        let is_link = ["http://", "https://"].iter().any(|start| link.len() > start.len() && link.to_ascii_lowercase().starts_with(start)) && link.len() <= 4000 && !link.contains(|letter: char| letter.is_whitespace() || letter.is_control() || matches!(letter, '"' | '<' | '>' | '`'));
        if !is_link {
            return Err(wrong("A link begins with http:// or https://".into()));
        }
        if options.network == Network::Off {
            return Err(wrong("A link needs a network".into()));
        }
    }
    for file in options.own.iter().map(|own| &own.file).chain(options.traffic.servers.iter().map(|server| &server.file).filter(|file| !file.is_empty())) {
        let about = fs::metadata(file).ok().filter(fs::Metadata::is_file).ok_or_else(|| wrong(format!("{file} is not there")))?;
        if about.len() > MOST_ALONG {
            return Err(wrong(format!("{file} is larger than 512 MB")));
        }
    }
    Ok(())
}

/// What was different from the usual, in a few words.
fn settings(options: &Options) -> Vec<String> {
    let (traffic, mut all) = (&options.traffic, vec![]);
    if options.network != Network::Off {
        let mut say = |is_so: bool, text: String| if is_so { all.push(text) };
        say(traffic.speed > 0, format!("{} kbit/s", traffic.speed));
        say(traffic.delay > 0, format!("{} ms delay", traffic.delay));
        say(traffic.loss > 0, format!("{} % lost", traffic.loss));
        let list: Vec<&str> = traffic.block.iter().map(|line| line.trim()).filter(|line| !line.is_empty()).collect();
        say(!list.is_empty() || traffic.only, format!("{}: {}", if traffic.only { "Only" } else { "Blocked" }, if list.is_empty() { "nobody".to_owned() } else { list.join(", ") }));
        say(options.network == Network::Simulated && traffic.answers != Answers::Found, if traffic.answers == Answers::NoNames { "No names exist" } else { "Every page says 404" }.into());
        say(!traffic.servers.is_empty(), format!("Own servers: {}", traffic.servers.iter().map(|server| server.address.as_str()).collect::<Vec<_>>().join(", ")));
        say(options.network == Network::Real && !traffic.proxy.trim().is_empty(), "Through a proxy".into());
        say(!options.opens_https, "HTTPS closed".into());
    }
    let mut say = |is_so: bool, text: String| if is_so { all.push(text) };
    say(!options.baits.is_empty(), format!("Planted: {}", options.baits.iter().map(|bait| format!("{bait:?}").to_lowercase()).collect::<Vec<_>>().join(", ")));
    say(!options.own.is_empty(), format!("{} own files", options.own.len()));
    say(!options.region.is_empty(), format!("Region {}", options.region));
    say(options.date.is_some(), "Another date".into());
    say(options.fetches, "Loaded from a link".into());
    all
}

fn send(mouth: &mut Mouth, file: &Path) -> io::Result<()> {
    let (mut file, mut piece) = (File::open(file)?, vec![0; PIECE]);
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(()),
            count => mouth.say(&ToGuest::Sample(piece[..count].to_vec()))?,
        }
    }
}

const MOST_BYTES: u64 = 6 << 30;
const MOST_FILES: usize = 3000;
const LEAST_FREE: u64 = 5 << 30;

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn strange() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "The machine said something that makes no sense")
}

/// The most that is taken of each kind, and where it goes.
fn place_for(folder: &Path, place: Place) -> (PathBuf, u64) {
    const MB: u64 = 1 << 20;
    let steps = folder.join("timeline");
    match place {
        Place::Steps => (steps.join("steps"), 3 << 30),
        Place::Names => (steps.join("names"), 600 * MB),
        Place::Stacks => (steps.join("stacks"), 1 << 30),
        Place::Details => (steps.join("details"), 2 << 30),
        Place::About => (steps.join("about.json"), 256 * MB),
        Place::Held(number, _) => (folder.join("incoming").join(number.to_string()), 128 * MB),
        Place::Activity => (folder.join("activity.json"), 256 * MB),
        Place::Changes => (folder.join("changes.json"), 256 * MB),
        Place::Packets => (folder.join("packets.pcapng"), (1 << 30) + 64 * MB),
        Place::Screen(number) => (folder.join("screens").join(format!("{number}.png")), 32 * MB),
        // Never under its own name or ending, so that nothing here can start it by accident.
        Place::Dropped(number) => (folder.join("dropped").join(format!("{number}.bin")), 64 * MB),
        Place::Run => (folder.join("run.json"), 64 * MB),
    }
}

/// Sends the file, follows the run and brings everything here.
pub fn run(line: (Ears, Mouth), setup: &Setup, sample: &Sample, live: &Live) -> io::Result<Recording> {
    let (mut ears, mut mouth) = line;
    let ToHost::Ready(version, _) = ears.hear()? else { return Err(strange()) };
    if version != VERSION {
        return Err(io::Error::other("The machine is from another version of Residue. Update it in the settings"));
    }
    // The machine does not have to know where things are on this PC.
    let mut told = sample.options.clone();
    let name_of = |path: &str| Path::new(path).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    told.own.iter_mut().for_each(|own| own.file = name_of(&own.file));
    told.traffic.servers.iter_mut().for_each(|server| server.file = name_of(&server.file));
    mouth.say(&ToGuest::Job(Box::new(Job { link: sample.link.clone(), name: sample.name.clone(), options: told, now: sample.options.date.unwrap_or_else(now) })))?;
    if sample.link.is_none() {
        send(&mut mouth, sample.file)?;
    }
    for (place, own) in sample.options.own.iter().enumerate() {
        mouth.say(&ToGuest::Also(Also::Own(place)))?;
        send(&mut mouth, Path::new(&own.file))?;
    }
    for (place, server) in sample.options.traffic.servers.iter().enumerate().filter(|(_, server)| !server.file.is_empty()) {
        mouth.say(&ToGuest::Also(Also::Server(place)))?;
        send(&mut mouth, Path::new(&server.file))?;
    }
    for (name, text) in sample.rules {
        mouth.say(&ToGuest::Rules(name.clone(), text.clone()))?;
    }
    mouth.say(&ToGuest::Go)?;
    if let Ok(mut place) = live.mouth.lock() {
        *place = Some(mouth);
    }
    if live.is_stopped() {
        live.stop();
    }
    live.change(|told| told.stage = Stage::Running);

    let started = now();
    let recordings = Recordings::new(setup);
    let (id, folder) = recordings.make_room()?;
    let result = take(&mut ears, &folder, live).and_then(|held| {
        let _ = live.order(&ToGuest::Bye);
        let run = settle_run(&folder)?;
        let network = match sample.options.network { Network::Off => "Off", Network::Simulated => "Simulated", Network::Real => "Real" };
        let about = Sandboxed { file: sample.name.clone(), sha256: sample.sha256.clone(), machine: sample.machine.clone(), network: network.into(), seconds: run.seconds, ended: run.ended, settings: settings(&sample.options), gaps: run.gaps };
        let recording = recordings.settle(&id, &sample.name, started, about, &held);
        if recording.is_ok() {
            trace(&folder, sample, &recordings, &id)?;
        }
        let _ = fs::remove_dir_all(folder.join("incoming"));
        recording
    });
    if let Ok(mut mouth) = live.mouth.lock() {
        *mouth = None;
    }
    live.change(|told| told.stage = Stage::Over);
    result.inspect_err(|_| drop(fs::remove_dir_all(&folder)))
}

type Held = HashMap<usize, (PathBuf, &'static str)>;

fn take(ears: &mut Ears, folder: &Path, live: &Live) -> io::Result<Held> {
    for name in ["timeline", "screens", "dropped", "incoming"] {
        fs::create_dir(folder.join(name))?;
    }
    let (mut held, mut files, mut bytes) = (Held::new(), 0, 0u64);
    let mut open: Option<(File, u64)> = None;
    loop {
        match ears.hear()? {
            ToHost::State(state) => live.change(|told| told.state = state),
            ToHost::Screen(picture) => {
                if picture.starts_with(b"\x89PNG") {
                    live.change(|told| {
                        told.screen = Some(Arc::new(picture));
                        told.number += 1;
                    });
                }
            }
            ToHost::Closing => live.change(|told| told.stage = Stage::Closing),
            ToHost::File(place, size) => {
                let (path, most) = place_for(folder, place);
                files += 1;
                bytes = bytes.saturating_add(size);
                if open.as_ref().is_some_and(|(_, left)| *left > 0) || size > most || files > MOST_FILES || bytes > MOST_BYTES {
                    return Err(strange());
                }
                if free_space(folder).is_some_and(|free| free < LEAST_FREE + size) {
                    return Err(io::Error::other("The disk is almost full"));
                }
                if let Place::Held(number, ending) = place {
                    held.insert(number as usize, (path.clone(), HeldEnding::name(ending)));
                }
                // The same place twice is refused.
                open = Some((File::create_new(path)?, size));
            }
            ToHost::Piece(piece) => {
                let Some((file, left)) = open.as_mut().filter(|(_, left)| *left >= piece.len() as u64) else { return Err(strange()) };
                file.write_all(&piece)?;
                *left -= piece.len() as u64;
            }
            ToHost::Done if open.as_ref().is_none_or(|(_, left)| *left == 0) => return Ok(held),
            ToHost::Failed(why) => return Err(io::Error::other(why.chars().filter(|letter| !letter.is_control()).take(300).collect::<String>())),
            _ => return Err(strange()),
        }
    }
}

/// Looks for clues in the file, in what it wrote and in its memory. The isolated reader opens them.
fn trace(folder: &Path, sample: &Sample, recordings: &Recordings, id: &str) -> io::Result<()> {
    let file = folder.join("run.json");
    let mut run: Run = serde_json::from_slice(&fs::read(&file)?)?;
    let mut files: Vec<(String, PathBuf)> = if sample.link.is_none() { vec![(sample.name.clone(), sample.file.to_owned())] } else { vec![] };
    files.extend(run.dropped.iter().enumerate().filter(|(_, file)| file.is_kept).map(|(place, file)| (file.path.clone(), folder.join("dropped").join(format!("{place}.bin")))));
    let (clues, gaps) = residue_engine::clues::gather(&files, &run, recordings.timeline(id).ok().as_ref());
    run.clues = clues;
    run.gaps.extend(gaps);
    fs::write(file, serde_json::to_vec(&run)?)
}

/// Reads the rest of what the machine tells, and writes it down the way we would.
fn settle_run(folder: &Path) -> io::Result<Run> {
    let file = folder.join("run.json");
    let mut run: Run = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).ok_or_else(strange)?;
    let short = |text: &mut String, most: usize| *text = text.chars().filter(|letter| !letter.is_control()).take(most).collect();
    short(&mut run.ended, 200);
    run.gaps.truncate(200);
    run.gaps.iter_mut().for_each(|gap| short(gap, 500));
    for request in &mut run.requests {
        [&mut request.host, &mut request.address, &mut request.method, &mut request.url, &mut request.agent, &mut request.note].into_iter().for_each(|text| short(text, 2000));
    }
    for request in &mut run.requests {
        for lines in [&mut request.asked, &mut request.answered] {
            lines.truncate(100);
            lines.iter_mut().for_each(|line| short(line, 1000));
        }
        [&mut request.kind, &mut request.fingerprint].into_iter().for_each(|text| short(text, 200));
    }
    run.baits.truncate(1000);
    // Not for the machine to say.
    run.clues.clear();
    for bait in &mut run.baits {
        [&mut bait.path, &mut bait.kind].into_iter().for_each(|text| short(text, 1000));
        for words in [&mut bait.acts, &mut bait.by] {
            words.truncate(100);
            words.iter_mut().for_each(|word| short(word, 300));
        }
    }
    run.shots.iter_mut().filter_map(|shot| shot.pressed.as_mut()).for_each(|name| short(name, 200));
    let has = |kind: &str, number: usize, ending: &str| folder.join(kind).join(format!("{number}.{ending}")).is_file();
    let shots = run.shots.len();
    run.shots.truncate((0..shots).take_while(|number| has("screens", *number, "png")).count());
    for (number, file) in run.dropped.iter_mut().enumerate() {
        short(&mut file.path, 1000);
        file.is_kept = has("dropped", number, "bin");
    }
    fs::write(file, serde_json::to_vec(&run)?)?;
    Ok(run)
}

/// What a recording from the sandbox has next to its timeline.
pub fn read(setup: &Setup, id: &str) -> io::Result<Run> {
    Ok(serde_json::from_slice(&fs::read(folder_of(setup, id)?.join("run.json"))?)?)
}

pub fn folder_of(setup: &Setup, id: &str) -> io::Result<PathBuf> {
    Ok(Recordings::new(setup).timeline_folder(id)?.with_file_name(""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timed_and_unlimited_runs_are_checked() {
        let with = |seconds| Options { seconds, ..Options::default() };
        assert!(check(&with(0), None).is_ok());
        assert!(check(&with(5), None).is_ok());
        assert!(check(&with(crate::guest::MOST_SECONDS), None).is_ok());
        assert!(check(&with(4), None).is_err());
        assert!(check(&with(crate::guest::MOST_SECONDS + 1), None).is_err());
    }
}
