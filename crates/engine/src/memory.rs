//! HeldKind a watched app has only in its memory: code that no file has, programs it unpacked, and the addresses and paths it
//! works with. Such code is kept as files. Everything else is searched once and then gone, because it can hold secrets.

use std::{
    collections::{BTreeMap, HashSet, hash_map::DefaultHasher},
    fs::{self, File, OpenOptions},
    hash::{Hash, Hasher},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Instant,
};
#[cfg(windows)]
use std::os::windows::fs::OpenOptionsExt;

use residue_analyze::{Clue, ClueKind, Mentions, evenness};
use residue_core::{activity::Surroundings, mask, path, steps::{Action, Origin, Step}};
use residue_platform::memory::{Kind, Memory, PAGE, Region};
use residue_worker::Match;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{reader::Reader, timeline::{New, Timeline}};

pub(crate) const FOLDER: &str = "memory";
/// Of all memory of one process.
const MOST_SEARCHED: u64 = 256 << 20;
const LARGEST: u64 = 128 << 20;
/// Pieces from one look. Browsers and .NET make a lot of code while they run.
const MOST_PIECES: usize = 40;
/// Of one watch.
const MOST_KEPT: usize = 400;
const MOST_BYTES: u64 = 1 << 30;
const MOST_WORDS: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum HeldKind {
    /// Code without a header.
    Code,
    /// A whole program that was not loaded from a file.
    Program,
    /// A loaded file whose code is no longer the one on the disk.
    Changed,
    /// The bytes of a program, but not laid out to run.
    Copy,
    /// Small pieces of code that lead calls to Windows through another library. Tools that load themselves into every program make them.
    Hooks,
}

/// Something from memory that was kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Held {
    /// "app.exe 1234"
    pub process: String,
    /// Microseconds since the start.
    pub time: u64,
    /// "0x1a0000"
    pub address: String,
    pub size: u64,
    pub kind: HeldKind,
    pub can_write: bool,
    /// The file it was loaded from, or the library that hooks lead to.
    pub source: String,
    /// Where it lies now. On disk only its place in the folder of the timeline.
    pub path: String,
    pub evenness: f64,
    /// Names of YARA rules that fit.
    pub rules: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum WordKind {
    Url,
    Address,
    Key,
    Path,
}

/// An address, key or path that is in the memory of a process and not in its file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Word {
    pub kind: WordKind,
    pub text: String,
    pub process: String,
}

/// HeldKind stays with a timeline.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub(crate) struct Kept {
    pub(crate) held: Vec<Held>,
    pub(crate) words: Vec<Word>,
    /// By process.
    pub(crate) matches: Vec<(String, Vec<Match>)>,
    pub(crate) gaps: Vec<String>,
    /// Wallets and the like, and the process they were in.
    #[serde(default)]
    pub(crate) clues: Vec<(String, Clue)>,
}

/// Memory that nobody has searched yet. Its file goes away with this.
struct Snapshot {
    file: File,
    path: PathBuf,
    /// Where a piece begins in the file, its address and its size. Pieces next to each other are one.
    pieces: Vec<(u64, u64, u64)>,
}

impl Snapshot {
    fn new(folder: &Path, name: &str) -> io::Result<Self> {
        let path = folder.join(name);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create_new(true);
        #[cfg(windows)]
        {
            const DELETE_ON_CLOSE: u32 = 0x0400_0000;
            const TEMPORARY: u32 = 0x100;
            const SHARE_ALL: u32 = 7;
            options.share_mode(SHARE_ALL).attributes(TEMPORARY).custom_flags(DELETE_ON_CLOSE);
        }
        let file = options.open(&path)?;
        Ok(Self { file, path, pieces: vec![] })
    }

    fn address(&self, at: u64) -> Option<(u64, u64)> {
        self.pieces.iter().find(|(place, _, size)| (*place..place + size).contains(&at)).map(|(place, address, size)| (address + (at - place), size - (at - place)))
    }
}

struct Unread {
    process: u16,
    label: String,
    program: String,
    snapshot: Option<Snapshot>,
    /// Places in `Kept::held`.
    held: Vec<usize>,
    /// When it was taken, on both clocks.
    time: u64,
    since: Instant,
}

/// HeldKind the timeline knows about memory while it is being watched.
#[derive(Default)]
pub(crate) struct Store {
    unread: Vec<Unread>,
    known: HashSet<u64>,
    bytes: u64,
    count: usize,
}

/// One look at one process.
pub(crate) struct Job {
    pub(crate) id: u32,
    /// Its place in the timeline.
    pub(crate) place: u16,
    pub(crate) label: String,
    pub(crate) program: String,
    /// Memory that the probe has made for itself.
    pub(crate) rooms: Vec<u64>,
    /// Everything it has, or only what can run.
    pub(crate) is_whole: bool,
    pub(crate) around: Surroundings,
    pub(crate) begun: Instant,
}

fn now(begun: Instant) -> u64 {
    (begun.elapsed().as_nanos() / 100) as u64
}

fn sum(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

impl Timeline {
    fn miss(&self, why: String) {
        if let Ok(mut names) = self.names.write()
            && !names.about.memory.gaps.contains(&why)
        {
            names.about.memory.gaps.push(why);
        }
    }

    /// Keeps one piece as a file. None if it is known already, or if there is no room for it.
    fn keep(&self, held: Held, bytes: &[u8], ending: &str) -> io::Result<Option<usize>> {
        let mut store = self.memory.lock().map_err(|_| io::Error::other("The timeline failed"))?;
        if !store.known.insert(sum(bytes) ^ sum(held.process.as_bytes())) {
            return Ok(None);
        }
        if store.count >= MOST_KEPT || store.bytes + bytes.len() as u64 > MOST_BYTES || self.is_full() {
            drop(store);
            self.miss("There was more code in memory than is kept".into());
            return Ok(None);
        }
        store.count += 1;
        store.bytes += bytes.len() as u64;
        // Two looks at the same place.
        let number = store.count;
        drop(store);
        let place = format!("{FOLDER}\\{number}");
        let path = format!("{place}\\{} {}.{ending}", held.process, held.address);
        fs::create_dir_all(self.folder().join(place))?;
        fs::write(self.folder().join(&path), bytes)?;
        let held = Held { path, evenness: f64::from(evenness(bytes) as f32), ..held };
        let mut names = self.names.write().map_err(|_| io::Error::other("The timeline failed"))?;
        names.about.memory.held.push(held);
        Ok(Some(names.about.memory.held.len() - 1))
    }

    fn say(&self, process: u16, time: u64, held: &Held) {
        let action = match held.kind {
            HeldKind::Code => Action::HeldCode,
            HeldKind::Program => Action::HeldProgram,
            HeldKind::Changed => Action::ChangedCode,
            HeldKind::Copy | HeldKind::Hooks => return,
        };
        let step = Step { note: held.source.clone(), amount: held.size, ..Step::new(action, held.address.clone()) };
        let _ = self.write(|add| add(New { time, process, thread: 0, origin: Origin::Snapshot, step, call: None }));
    }

    /// Reads the memory of a process. The process may go on or end as soon as this returns.
    pub(crate) fn take_memory(&self, job: &Job) {
        let Some(memory) = Memory::open(job.id) else {
            let detail = if cfg!(target_os = "macos") { " The target must permit debugging and macOS must authorize task access." } else { "" };
            self.miss(format!("{}: memory access denied or process exited.{detail}", job.label));
            return;
        };
        let _ = fs::create_dir_all(self.folder().join(FOLDER));
        let regions = memory.regions();
        let mut found = Vec::new();
        for area in regions.chunk_by(|one, other| one.area == other.area) {
            let Some(kind) = suspicious(&memory, area, job) else { continue };
            if found.len() == MOST_PIECES {
                self.miss(format!("{}: more than {MOST_PIECES} pieces of code in memory", job.label));
                break;
            }
            match self.take_area(&memory, area, &regions, kind, job) {
                Ok(held) => found.extend(held),
                Err(error) => self.miss(format!("{}: {error}", job.label)),
            }
        }
        let snapshot = job.is_whole.then(|| self.search(&memory, &regions, job)).and_then(|taken| taken.inspect_err(|error| self.miss(format!("{}: {error}", job.label))).ok());
        if (snapshot.is_some() || !found.is_empty()) && let Ok(mut store) = self.memory.lock() {
            store.unread.push(Unread { process: job.place, label: job.label.clone(), program: job.program.clone(), snapshot, held: found, time: now(job.begun), since: Instant::now() });
        }
    }

    fn take_area(&self, memory: &Memory, area: &[Region], all: &[Region], (kind, source): (HeldKind, String), job: &Job) -> io::Result<Option<usize>> {
        // Only what can run, if there is a lot around it.
        let whole = area.last().map_or(0, |last| last.address + last.size) - area[0].address;
        let parts: Vec<&Region> = if whole <= LARGEST { area.iter().collect() } else { area.iter().filter(|part| part.can_run).take(1).collect() };
        let (first, last) = (parts[0], parts[parts.len() - 1]);
        let mut bytes = vec![0; (last.address + last.size - first.address).min(LARGEST) as usize];
        for part in &parts {
            let from = (part.address - first.address) as usize;
            let to = (from + part.size as usize).min(bytes.len());
            memory.read(part.address, &mut bytes[from..to]);
        }
        if bytes.iter().all(|byte| *byte == 0) {
            return Ok(None);
        }
        let has_header = bytes.starts_with(b"MZ");
        let (kind, source) = match kind {
            HeldKind::Code if has_header => (HeldKind::Program, source),
            HeldKind::Code => hooks_of(memory, &bytes, all, job).map_or((kind, source), |library| (HeldKind::Hooks, library)),
            _ => (kind, source),
        };
        let ending = if has_header { "mapped" } else if memory.is_32 { "code32" } else { "code64" };
        let time = now(job.begun);
        let held = Held { process: job.label.clone(), time: time / 10, address: format!("{:#x}", first.address), size: bytes.len() as u64, kind, can_write: area.iter().any(|part| part.can_run && part.can_write), source, path: String::new(), evenness: 0.0, rules: vec![] };
        let place = self.keep(held.clone(), &bytes, ending)?;
        if place.is_some() {
            self.say(job.place, time, &held);
        }
        Ok(place)
    }

    /// Copies everything of its own to a file that goes away again.
    fn search(&self, memory: &Memory, regions: &[Region], job: &Job) -> io::Result<Snapshot> {
        const PART: u64 = 1 << 20;
        let mut snapshot = Snapshot::new(&self.folder().join(FOLDER), &format!("{}-{}", job.id, now(job.begun)))?;
        let (mut at, mut buffer) = (0, Vec::new());
        for region in regions.iter().filter(|region| region.kind == Kind::Private && !region.can_run && !job.rooms.contains(&region.area)) {
            if at + region.size > MOST_SEARCHED {
                self.miss(format!("{}: only {} MB of its memory were searched", job.label, at >> 20));
                break;
            }
            match snapshot.pieces.last_mut() {
                Some((_, address, size)) if *address + *size == region.address => *size += region.size,
                last => {
                    // So that nothing seems to go on in the next piece.
                    if last.is_some() {
                        snapshot.file.write_all(&[0; PAGE as usize])?;
                        at += PAGE;
                    }
                    snapshot.pieces.push((at, region.address, region.size));
                }
            }
            for from in (0..region.size).step_by(PART as usize) {
                buffer.clear();
                buffer.resize(PART.min(region.size - from) as usize, 0);
                memory.read(region.address + from, &mut buffer);
                snapshot.file.write_all(&buffer)?;
            }
            at += region.size;
        }
        Ok(snapshot)
    }

    /// Whether somebody should call `read_memory`.
    pub fn has_unread_memory(&self) -> bool {
        self.memory.lock().is_ok_and(|store| !store.unread.is_empty())
    }

    /// Whether something that was taken is not searched to its end yet.
    pub fn is_searching_memory(&self) -> bool {
        self.has_unread_memory() || self.reading.try_lock().is_err()
    }

    /// Searches what was taken, in the isolated reader.
    pub fn read_memory(&self, rules: &[(String, String)]) {
        // The next one waits, so that everything is done when it returns.
        let Ok(_turn) = self.reading.lock() else { return };
        let unread = self.memory.lock().map(|mut store| std::mem::take(&mut store.unread)).unwrap_or_default();
        if unread.is_empty() {
            return;
        }
        let reader = match Reader::new() {
            Ok(reader) => reader,
            Err(error) => return self.miss(error.to_string()),
        };
        // Many processes of an app are the same program.
        let mut programs: BTreeMap<String, Mentions> = BTreeMap::new();
        for unread in unread {
            let own = programs.entry(unread.program.to_lowercase()).or_insert_with(|| reader.memory(&[Path::new(&unread.program)], &[]).pop().map(|looked| looked.mentions).unwrap_or_default());
            self.learn(&unread, own, &reader, rules);
        }
    }

    fn learn(&self, unread: &Unread, own: &Mentions, reader: &Reader, rules: &[(String, String)]) {
        let held: Vec<(usize, PathBuf)> = self.names.read().map(|names| unread.held.iter().filter_map(|place| Some((*place, self.folder().join(&names.about.memory.held.get(*place)?.path)))).collect()).unwrap_or_default();
        let files: Vec<&Path> = unread.snapshot.iter().map(|snapshot| snapshot.path.as_path()).chain(held.iter().map(|(_, path)| path.as_path())).collect();
        let mut looked = reader.memory(&files, rules).into_iter();
        let mut words = Vec::new();
        let mut matches = Vec::new();
        let mut clues = Vec::new();
        if let Some(snapshot) = &unread.snapshot && let Some(looked) = looked.next() {
            looked.problems.into_iter().for_each(|why| self.miss(format!("{}: {why}", unread.label)));
            words.extend(self.words(looked.mentions, own, &unread.label));
            clues.extend(looked.clues);
            for mut found in looked.matches {
                for (_, place, _) in &mut found.places {
                    *place = snapshot.address(*place as u64).map_or(0, |(address, _)| address as usize);
                }
                matches.push(found);
            }
            for inlay in looked.programs {
                // One that goes beyond its piece is not whole.
                let Some((address, _)) = snapshot.address(inlay.at as u64).filter(|(_, rest)| inlay.size as u64 <= *rest) else { continue };
                if let Err(error) = self.cut(unread, snapshot, inlay.at as u64, inlay.size, address, inlay.is_mapped) {
                    self.miss(format!("{}: {error}", unread.label));
                }
            }
        }
        for ((place, path), looked) in held.iter().zip(looked) {
            looked.problems.into_iter().for_each(|why| self.miss(format!("{}: {why}", path::name(&path.to_string_lossy()))));
            words.extend(self.words(looked.mentions, own, &unread.label));
            clues.extend(looked.clues);
            if let Ok(mut names) = self.names.write() && let Some(held) = names.about.memory.held.get_mut(*place) {
                held.rules = looked.matches.iter().map(|found| found.rule.name.clone()).collect();
            }
            matches.extend(looked.matches);
        }
        if let Ok(mut names) = self.names.write() {
            let kept = &mut names.about.memory;
            kept.words.extend(words);
            kept.words.sort_unstable();
            kept.words.dedup();
            // Mail addresses and logins in memory are mostly those of the person.
            kept.clues.extend(clues.into_iter().filter(|clue| !matches!(clue.kind, ClueKind::Mail | ClueKind::Login)).map(|clue| (unread.label.clone(), clue)));
            kept.clues.sort_unstable();
            kept.clues.dedup();
            kept.clues.truncate(MOST_WORDS);
            if !matches.is_empty() {
                kept.matches.push((unread.label.clone(), matches));
            }
        }
    }

    /// What the memory gives away, and the process it was in.
    pub fn clues(&self) -> Vec<(String, Clue)> {
        self.names.read().map(|names| names.about.memory.clues.clone()).unwrap_or_default()
    }

    /// Takes out what we have put there ourselves.
    pub fn forget_clues(&self, own: &HashSet<String>) {
        if let Ok(mut names) = self.names.write() {
            names.about.memory.clues.retain(|(_, clue)| !own.contains(&clue.value));
        }
    }

    /// Without what its file says anyway.
    fn words(&self, found: Mentions, own: &Mentions, process: &str) -> Vec<Word> {
        let mut all = Vec::new();
        // Every process has a copy of the settings of the person.
        let around = std::env::vars_os().map(|(name, value)| format!("{}={}", name.to_string_lossy(), value.to_string_lossy())).collect::<Vec<_>>().join("\n").to_lowercase();
        let is_ours = |text: &str| {
            let text = text.to_lowercase();
            around.contains(&text) || text.contains("residue-probe")
        };
        let kinds = [(WordKind::Url, found.urls, &own.urls), (WordKind::Address, found.addresses, &own.addresses), (WordKind::Key, found.keys, &own.keys), (WordKind::Path, found.paths, &own.paths)];
        for (kind, found, own) in kinds {
            let own: HashSet<&String> = own.iter().collect();
            let count = found.len();
            all.extend(found.into_iter().filter(|text| !own.contains(text) && !is_ours(text)).take(MOST_WORDS).map(|text| Word { kind, text: if kind == WordKind::Url { mask::address(&text) } else { text }, process: process.to_owned() }));
            if count > MOST_WORDS + own.len() {
                self.miss(format!("{process}: more addresses and paths in memory than are shown"));
            }
        }
        all
    }

    /// A program inside of other memory.
    fn cut(&self, unread: &Unread, snapshot: &Snapshot, at: u64, size: usize, address: u64, is_mapped: bool) -> io::Result<()> {
        let mut file = File::open(&snapshot.path)?;
        let mut bytes = vec![0; size];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut bytes)?;
        let is_own = File::open(&unread.program).and_then(|mut file| {
            let mut begin = vec![0; size.min(1 << 20)];
            file.read_exact(&mut begin).map(|()| bytes.starts_with(&begin))
        });
        // Some look at their own file, for example at what is attached to it.
        if is_own.unwrap_or(false) {
            return Ok(());
        }
        let time = unread.time + (unread.since.elapsed().as_nanos() / 100) as u64;
        let held = Held {
            process: unread.label.clone(), time: unread.time / 10, address: format!("{address:#x}"), size: size as u64, kind: if is_mapped { HeldKind::Program } else { HeldKind::Copy }, can_write: true, source: String::new(), path: String::new(), evenness: 0.0, rules: vec![],
        };
        if self.keep(held.clone(), &bytes, if is_mapped { "mapped" } else { "bin" })?.is_some() {
            self.say(unread.process, time, &held);
        }
        Ok(())
    }

    /// Pieces and words.
    pub fn memory_counts(&self) -> (usize, usize) {
        self.names.read().map(|names| (names.about.memory.held.len(), names.about.memory.words.len())).unwrap_or_default()
    }

    pub fn held(&self) -> Vec<Held> {
        let mut held = self.names.read().map(|names| names.about.memory.held.clone()).unwrap_or_default();
        held.iter_mut().filter(|held| !held.path.is_empty()).for_each(|held| held.path = self.folder().join(&held.path).to_string_lossy().into_owned());
        held
    }

    pub fn words_in_memory(&self) -> Vec<Word> {
        self.names.read().map(|names| names.about.memory.words.clone()).unwrap_or_default()
    }
}

/// Where a piece from another PC goes. Its name shows whose it was, and nothing in it can lead anywhere else.
pub(crate) fn place_of(place: usize, held: &Held, ending: &str) -> String {
    let clean = |text: &str| text.chars().filter(|letter| letter.is_ascii_alphanumeric() || " _-.".contains(*letter)).take(60).collect::<String>().replace("..", "");
    format!("{FOLDER}\\{}\\{} {}.{ending}", place + 1, clean(&held.process), clean(&held.address))
}

/// The library that a nearly empty piece of code leads to, if that is neither the app nor Windows.
fn hooks_of(memory: &Memory, bytes: &[u8], all: &[Region], job: &Job) -> Option<String> {
    if bytes.iter().filter(|byte| **byte != 0).count() * 4 > bytes.len() {
        return None;
    }
    let size = if memory.is_32 { 4 } else { 8 };
    let mut areas: Vec<u64> = (0..bytes.len().saturating_sub(size)).step_by(4).filter_map(|at| {
        let address = if size == 4 { u64::from(u32::from_le_bytes(*bytes[at..].first_chunk()?)) } else { u64::from_le_bytes(*bytes[at..].first_chunk()?) };
        let region = &all[all.partition_point(|region| region.address <= address).checked_sub(1)?];
        (region.kind == Kind::Image && region.can_run && address < region.address + region.size).then_some(region.area)
    }).collect();
    areas.sort_unstable();
    areas.dedup();
    areas.into_iter().filter_map(|area| Some(job.around.disk_path(&memory.file_of(area)?))).find(|file| !path::is_within(file, &job.around.windows) && !path::same(file, &job.program))
}

/// Whether a piece of memory has code that no file has.
fn suspicious(memory: &Memory, area: &[Region], job: &Job) -> Option<(HeldKind, String)> {
    /// Some programs change a few places of their own when they start.
    const FEW: usize = 3;
    let first = area.first()?;
    let code: Vec<&Region> = area.iter().filter(|part| part.can_run).collect();
    if code.is_empty() || job.rooms.contains(&first.area) {
        return None;
    }
    if first.kind != Kind::Image {
        return Some((HeldKind::Code, String::new()));
    }
    let file = job.around.disk_path(&memory.file_of(first.area)?);
    // Windows' own libraries are changed by every tool that watches programs, and by this one too.
    if path::is_within(&file, &job.around.windows) || path::name(&file).to_lowercase().starts_with("residue-probe") {
        return None;
    }
    let changed: usize = code.iter().map(|part| memory.changed_pages(part.address, part.size)).sum();
    let all: u64 = code.iter().map(|part| part.size / PAGE).sum();
    (changed >= FEW || changed as u64 * 4 >= all.max(1)).then_some((HeldKind::Changed, file))
}

