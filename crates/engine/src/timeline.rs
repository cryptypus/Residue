//! Everything an app did, in order, on disk. Millions of steps are normal, so only names stay in memory, and a search
//! that was made before only looks at what is new.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, AtomicUsize, Ordering::{Acquire, Relaxed, Release}},
    },
};
#[cfg(windows)]
use std::os::windows::fs::FileExt;
#[cfg(unix)]
use std::os::unix::fs::FileExt;

use rayon::prelude::*;
use residue_core::{
    activity::Activity,
    compare::{Change, Kind, What},
    record::Call,
    steps::{Action, Group, Origin, Step, argument},
};
use residue_worker::Match;
use residue_wire::SPECS;
use serde::{Deserialize, Serialize};
use serde_json::json;
use ts_rs::TS;

use crate::findings::Marks;
use crate::graph::Digest;
use crate::memory::{Kept, Store};
use crate::lists::{BARS, Choice, Facet, Filter, MOST_CHOICES, PAGE, Page, Query, Row, Timeline as Bars, amount};
use crate::search::{Pattern, choice_fits, pieces};

/// Bytes of one step on disk.
pub(crate) const SIZE: usize = 48;
/// Steps that are searched together.
const CHUNK: usize = 1 << 16;
/// Names beyond this are left out, so that no app can fill the memory.
const MOST_NAMES: usize = 512 << 20;
/// Recording ends while there is still this much room on the disk.
const LEAST_FREE: u64 = 5 << 30;
pub(crate) const PER_SECOND: u64 = 10_000_000;

fn poisoned<T>(_: T) -> io::Error {
    io::Error::other("The timeline failed")
}

/// A step the way it lies on disk. Names are numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Slot {
    /// 100 ns since the start.
    pub(crate) time: u64,
    pub(crate) amount: u64,
    /// Where its details are, plus one.
    pub(crate) detail: u64,
    pub(crate) target: u32,
    pub(crate) note: u32,
    pub(crate) stack: u32,
    pub(crate) thread: u32,
    pub(crate) process: u16,
    pub(crate) action: u8,
    /// Where it comes from, and whether it worked.
    pub(crate) origin: u8,
}

const HAS_FAILED: u8 = 0x80;

impl Slot {
    fn bytes(&self) -> [u8; SIZE] {
        let mut bytes = [0; SIZE];
        let (longs, rest) = bytes.split_at_mut(24);
        for (place, value) in longs.chunks_exact_mut(8).zip([self.time, self.amount, self.detail]) {
            place.copy_from_slice(&value.to_le_bytes());
        }
        for (place, value) in rest.chunks_exact_mut(4).zip([self.target, self.note, self.stack, self.thread]) {
            place.copy_from_slice(&value.to_le_bytes());
        }
        bytes[40..42].copy_from_slice(&self.process.to_le_bytes());
        bytes[42] = self.action;
        bytes[43] = self.origin;
        bytes
    }

    pub(crate) fn read(bytes: &[u8]) -> Self {
        let long = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap_or_default());
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap_or_default());
        Self { time: long(0), amount: long(8), detail: long(16), target: word(24), note: word(28), stack: word(32), thread: word(36), process: u16::from_le_bytes([bytes[40], bytes[41]]), action: bytes[42], origin: bytes[43] }
    }

    pub(crate) fn action(&self) -> Action {
        Action::ALL[usize::from(self.action).min(Action::ALL.len() - 1)]
    }

    pub(crate) fn is_ok(&self) -> bool {
        self.origin & HAS_FAILED == 0
    }

    /// What was moved. For other actions the amount is something else, such as the number of a process.
    pub(crate) fn amount_in_bytes(&self) -> u64 {
        if matches!(self.action().group(), Group::Files | Group::Network | Group::Memory | Group::Injection) { self.amount } else { 0 }
    }

    fn seconds(&self) -> u32 {
        (self.time / PER_SECOND) as u32
    }
}

/// How a process is watched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Depth {
    /// From its first instruction.
    Whole,
    /// With the probe, but it ran before.
    Joined,
    /// Only what Windows tells. With the reason.
    Outside(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: u32,
    pub parent: u32,
    pub name: String,
    pub path: String,
    pub depth: Depth,
    /// Calls that the probe could not watch.
    pub unwatched: Vec<String>,
    /// The code it ended with.
    pub exit: Option<u32>,
    /// The part of Windows that started it for the app, such as "service Name".
    #[serde(default)]
    pub via: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Module {
    base: u64,
    size: u64,
    path: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub(crate) struct About {
    pub(crate) processes: Vec<Participant>,
    /// By the place of the process in the list above.
    modules: Vec<Vec<Module>>,
    lost: u64,
    /// What some values were set to, by the numbers of the key and the name. Only where programs are started from.
    #[serde(default, with = "pairs")]
    pub(crate) data: HashMap<(u32, u32), String>,
    /// Files it wrote that fit rules about files, and those that could not be read.
    #[serde(default)]
    pub(crate) matches: Vec<(String, Vec<Match>)>,
    #[serde(default)]
    pub(crate) unread: Vec<String>,
    #[serde(default)]
    pub(crate) memory: Kept,
    /// Planted files whose contents left the machine.
    #[serde(default)]
    pub(crate) sent: Vec<String>,
    /// What its programs said about themselves, by their path in lower case.
    #[serde(default)]
    pub(crate) products: HashMap<String, [String; 4]>,
}

/// JSON has no keys with two numbers.
mod pairs {
    use std::collections::HashMap;

    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(data: &HashMap<(u32, u32), String>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(data)
    }

    pub fn deserialize<'a, D: Deserializer<'a>>(deserializer: D) -> Result<HashMap<(u32, u32), String>, D::Error> {
        Ok(Vec::<((u32, u32), String)>::deserialize(deserializer)?.into_iter().collect())
    }
}

#[derive(Default)]
pub(crate) struct Names {
    pub(crate) texts: Vec<Arc<str>>,
    stacks: Vec<Arc<[u64]>>,
    pub(crate) about: About,
}

struct Writer {
    waiting: BinaryHeap<Reverse<(Slot, u64)>>,
    /// Keeps steps of the same moment in the order they came.
    next: u64,
    rows: File,
    names: File,
    stacks: File,
    details: File,
    detail_bytes: Vec<u8>,
    details_at: u64,
    text_places: HashMap<Arc<str>, u32>,
    stack_places: HashMap<Arc<[u64]>, u32>,
    text_size: usize,
    /// Names and stacks that are not on disk yet.
    unsaved: (usize, usize),
    is_full: bool,
}

/// One step to be added.
pub struct New<'a> {
    pub time: u64,
    pub process: u16,
    pub thread: u32,
    pub origin: Origin,
    pub step: Step,
    pub call: Option<&'a Call<'a>>,
}

pub struct Timeline {
    folder: PathBuf,
    rows: File,
    details: File,
    pub(crate) names: RwLock<Names>,
    writer: Mutex<Option<Writer>>,
    count: AtomicUsize,
    lost: AtomicU64,
    /// Steps that came after the disk was full.
    left_out: AtomicU64,
    pub(crate) scans: Mutex<Vec<Scan>>,
    is_temporary: bool,
    /// It is from another PC, such as the sandbox. Its paths mean nothing here, and are never opened.
    pub(crate) is_foreign: bool,
    pub(crate) digest: Mutex<Digest>,
    pub(crate) marks: Mutex<Option<Marks>>,
    pub(crate) memory: Mutex<Store>,
    pub(crate) reading: Mutex<()>,
}

/// Numbers that are mostly small take little room.
fn put(bytes: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        bytes.push(value as u8 | 0x80);
        value >>= 7;
    }
    bytes.push(value as u8);
}

fn take(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for place in 0..10 {
        let (first, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(first & 0x7f).checked_shl(place * 7)?;
        if first & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

impl Timeline {
    /// `is_temporary` means that the folder goes away with it.
    pub fn create(folder: &Path, is_temporary: bool) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let make = |name: &str| OpenOptions::new().read(true).append(true).create_new(true).open(folder.join(name));
        let writer = Writer {
            waiting: BinaryHeap::new(),
            next: 0,
            rows: make("steps")?,
            names: make("names")?,
            stacks: make("stacks")?,
            details: make("details")?,
            detail_bytes: Vec::new(),
            details_at: 0,
            text_places: HashMap::new(),
            stack_places: HashMap::new(),
            text_size: 0,
            unsaved: (0, 0),
            is_full: false,
        };
        let timeline = Self {
            rows: File::open(folder.join("steps"))?,
            details: File::open(folder.join("details"))?,
            folder: folder.to_owned(),
            names: RwLock::default(),
            writer: Mutex::new(Some(writer)),
            count: AtomicUsize::new(0),
            lost: AtomicU64::new(0),
            left_out: AtomicU64::new(0),
            scans: Mutex::default(),
            is_temporary,
            is_foreign: false,
            digest: Mutex::default(),
            marks: Mutex::default(),
            memory: Mutex::default(),
            reading: Mutex::default(),
        };
        // The first of each is nothing, so that 0 can mean nothing.
        if let (Ok(mut writer), Ok(mut names)) = (timeline.writer.lock(), timeline.names.write())
            && let Some(writer) = writer.as_mut()
        {
            writer.text(&mut names, "");
            writer.stack(&mut names, &[]);
        }
        Ok(timeline)
    }

    /// One that was finished before.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let damaged = || io::Error::new(io::ErrorKind::InvalidData, "The timeline is damaged");
        let rows = File::open(folder.join("steps"))?;
        let mut names = Names { about: serde_json::from_slice(&fs::read(folder.join("about.json"))?)?, ..Names::default() };
        let texts = fs::read(folder.join("names"))?;
        let mut rest = texts.as_slice();
        while !rest.is_empty() {
            let length = take(&mut rest).ok_or_else(damaged)? as usize;
            let (text, after) = rest.split_at_checked(length).ok_or_else(damaged)?;
            names.texts.push(String::from_utf8_lossy(text).into());
            rest = after;
        }
        let stacks = fs::read(folder.join("stacks"))?;
        let mut rest = stacks.as_slice();
        while !rest.is_empty() {
            let count = take(&mut rest).ok_or_else(damaged)?;
            names.stacks.push((0..count.min(64)).map(|_| take(&mut rest)).collect::<Option<Vec<u64>>>().ok_or_else(damaged)?.into());
        }
        Ok(Self {
            count: AtomicUsize::new(rows.metadata()?.len() as usize / SIZE),
            rows,
            details: File::open(folder.join("details"))?,
            folder: folder.to_owned(),
            lost: AtomicU64::new(names.about.lost),
            left_out: AtomicU64::new(0),
            names: RwLock::new(names),
            writer: Mutex::new(None),
            scans: Mutex::default(),
            is_temporary: false,
            is_foreign: false,
            digest: Mutex::default(),
            marks: Mutex::default(),
            memory: Mutex::default(),
            reading: Mutex::default(),
        })
    }

    /// One from another PC.
    pub fn open_foreign(folder: &Path) -> io::Result<Self> {
        let mut timeline = Self::open(folder)?;
        timeline.is_foreign = true;
        Ok(timeline)
    }

    /// Checks one that was just brought here. `held` has the pieces of memory that came along, by their place in the list, and their endings.
    /// They are moved into the timeline, under names that are made here.
    pub fn settle(folder: &Path, held: &HashMap<usize, (PathBuf, &'static str)>) -> io::Result<()> {
        let file = folder.join("about.json");
        let mut about: About = serde_json::from_slice(&fs::read(&file)?)?;
        about.processes.truncate(usize::from(u16::MAX));
        about.sent.truncate(1000);
        about.memory.clues.truncate(10_000);
        about.modules.resize_with(about.processes.len(), Vec::new);
        for (place, piece) in about.memory.held.iter_mut().enumerate() {
            piece.path = match held.get(&place) {
                Some((from, ending)) => {
                    let path = crate::memory::place_of(place, piece, ending);
                    let to = folder.join(&path);
                    fs::create_dir_all(to.parent().unwrap_or(folder))?;
                    fs::rename(from, to)?;
                    path
                }
                None => String::new(),
            };
        }
        fs::write(file, serde_json::to_vec(&about)?)?;
        Self::open(folder).map(drop)
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// Its number is needed for every step it makes.
    pub fn join(&self, process: Participant) -> io::Result<u16> {
        let mut names = self.names.write().map_err(poisoned)?;
        let place = u16::try_from(names.about.processes.len()).map_err(|_| io::Error::other("Too many processes"))?;
        names.about.processes.push(process);
        names.about.modules.push(Vec::new());
        Ok(place)
    }

    pub fn change(&self, process: u16, change: impl FnOnce(&mut Participant)) {
        if let Ok(mut names) = self.names.write()
            && let Some(process) = names.about.processes.get_mut(usize::from(process))
        {
            change(process);
        }
    }

    /// What a value holds now. It must have been told before that it was set.
    pub fn tell(&self, key: &str, value: &str, data: String) {
        let Ok(writer) = self.writer.lock() else { return };
        let Some(writer) = writer.as_ref() else { return };
        if let (Some(key), Some(value), Ok(mut names)) = (writer.text_places.get(key), writer.text_places.get(value), self.names.write()) {
            names.about.data.insert((*key, *value), data);
        }
    }

    /// What a value was set to, if that is known.
    pub fn told(&self, key: &str, value: &str) -> Option<String> {
        let names = self.names.read().ok()?;
        names.about.data.iter().find(|((known, name), _)| [(*known, key), (*name, value)].iter().all(|(place, text)| names.texts.get(*place as usize).is_some_and(|known| **known == **text))).map(|(_, data)| data.clone())
    }

    /// Files that were written and are still there, in the order they appeared.
    pub fn written(&self) -> Vec<PathBuf> {
        let count = self.len();
        let places: HashSet<u32> = (0..count.div_ceil(CHUNK)).into_par_iter().flat_map_iter(|chunk| {
            let from = chunk * CHUNK;
            self.read_rows(from, (from + CHUNK).min(count)).chunks_exact(SIZE).map(Slot::read).filter(|slot| slot.is_ok() && matches!(slot.action(), Action::CreatedFile | Action::WroteFile | Action::RenamedFile)).map(|slot| slot.target).collect::<HashSet<_>>()
        }).collect();
        let mut places: Vec<u32> = places.into_iter().collect();
        places.sort_unstable();
        let Ok(names) = self.names.read() else { return vec![] };
        let mut known = HashSet::new();
        places.into_iter().filter_map(|place| names.texts.get(place as usize)).filter(|path| !path.starts_with(r"\\.\") && known.insert(path.to_lowercase())).map(|path| PathBuf::from(&**path)).filter(|path| path.is_absolute() && path.is_file()).collect()
    }

    /// What rules about files said about them. Before `finish`, so that it is kept.
    pub fn mark(&self, matches: Vec<(String, Vec<Match>)>, unread: Vec<String>) {
        if let Ok(mut names) = self.names.write() {
            names.about.matches = matches;
            names.about.unread = unread;
        }
    }

    /// Planted files whose contents were seen in what was sent.
    pub fn tell_sent(&self, paths: Vec<String>) {
        if let Ok(mut names) = self.names.write() {
            names.about.sent = paths;
        }
    }

    /// Changes that nobody was seen making, found by comparing the PC before and after.
    pub fn add_found(&self, changes: &[Change], activity: &Activity) -> io::Result<()> {
        let seen: Vec<String> = activity.files.iter().filter(|file| file.is_new || file.is_deleted || file.written > 0).map(|file| file.path.to_lowercase())
            .chain(activity.keys.iter().filter(|key| key.is_new || key.is_deleted).map(|key| key.path.to_lowercase()))
            .chain(activity.keys.iter().flat_map(|key| key.changed.iter().map(|value| format!(r"{}\{value}", key.path).to_lowercase()))).collect();
        let mut seen = seen;
        seen.sort_unstable();
        let full = |change: &Change| change.value.as_ref().map_or_else(|| change.path.clone(), |value| format!(r"{}\{value}", change.path));
        let was_seen = |change: &Change| {
            let path = full(change).to_lowercase();
            let inside = format!(r"{path}\");
            // A folder or key is explained by what was made in it.
            seen.binary_search(&path).is_ok() || change.kind != Kind::File && seen.get(seen.partition_point(|known| *known < inside)).is_some_and(|known| known.starts_with(&inside))
        };
        let left: Vec<&Change> = changes.iter().filter(|change| !was_seen(change)).collect();
        if left.is_empty() {
            return Ok(());
        }
        let time = self.len().checked_sub(1).map(|last| self.read_rows(last, last + 1)).filter(|bytes| !bytes.is_empty()).map_or(0, |bytes| Slot::read(&bytes).time);
        let process = self.join(Participant { id: 0, parent: 0, name: "Unknown".into(), path: String::new(), depth: Depth::Outside("Found by comparing".into()), unwatched: vec![], exit: None, via: None })?;
        self.write(|add| {
            for change in left {
                let action = match (change.kind, change.what) {
                    (Kind::File | Kind::Folder, What::Added) => Action::CreatedFile,
                    (Kind::File | Kind::Folder, What::Changed) => Action::WroteFile,
                    (Kind::File | Kind::Folder, What::Removed) => Action::DeletedFile,
                    (Kind::Key, What::Removed) => Action::DeletedKey,
                    (Kind::Key, _) => Action::CreatedKey,
                    (Kind::Value, What::Removed) => Action::DeletedValue,
                    (Kind::Value, _) => Action::SetValue,
                };
                let step = Step { note: change.value.clone().unwrap_or_default(), amount: change.bytes, ..Step::new(action, change.path.clone()) };
                add(New { time, process, thread: 0, origin: Origin::Snapshot, step, call: None });
            }
        })
    }

    pub fn processes(&self) -> Vec<Participant> {
        self.names.read().map(|names| names.about.processes.clone()).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.count.load(Acquire)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn lost(&self) -> u64 {
        self.lost.load(Relaxed) + self.left_out.load(Relaxed)
    }

    pub fn is_full(&self) -> bool {
        self.left_out.load(Relaxed) > 0
    }

    pub fn set_lost(&self, lost: u64) {
        self.lost.store(lost, Relaxed);
    }

    /// Steps may come in any order as long as they are not older than what `save` has let through.
    pub fn write(&self, fill: impl FnOnce(&mut dyn FnMut(New))) -> io::Result<()> {
        let mut writer = self.writer.lock().map_err(poisoned)?;
        let Some(writer) = writer.as_mut() else { return Err(io::Error::other("The timeline is finished")) };
        let mut names = self.names.write().map_err(poisoned)?;
        fill(&mut |new| {
            if writer.is_full {
                self.left_out.fetch_add(1, Relaxed);
                return;
            }
            if new.step.action == Action::Loaded
                && let Some(modules) = names.about.modules.get_mut(usize::from(new.process))
                && let Some(call) = new.call
            {
                modules.push(Module { base: call.args[0], size: call.args[1], path: new.step.target.clone() });
            }
            let detail = new.call.map_or(0, |call| writer.detail(call));
            let slot = Slot {
                time: new.time,
                amount: new.step.amount,
                detail,
                target: writer.text(&mut names, &new.step.target),
                note: writer.text(&mut names, &new.step.note),
                stack: new.call.map_or(0, |call| writer.stack(&mut names, &call.frames)),
                thread: new.thread,
                process: new.process,
                action: new.step.action as u8,
                origin: new.origin as u8 | if new.step.is_ok { 0 } else { HAS_FAILED },
            };
            writer.waiting.push(Reverse((slot, writer.next)));
            writer.next += 1;
        });
        Ok(())
    }

    /// Writes every step from before `until`. Later ones wait, because older ones could still come.
    pub fn save(&self, until: u64) -> io::Result<()> {
        let mut writer = self.writer.lock().map_err(poisoned)?;
        let Some(writer) = writer.as_mut() else { return Ok(()) };
        let mut rows = Vec::new();
        while let Some(Reverse((slot, _))) = writer.waiting.peek()
            && slot.time < until
        {
            rows.extend(slot.bytes());
            writer.waiting.pop();
        }
        if rows.is_empty() {
            return Ok(());
        }
        // Names and details first. A step on disk never points to something that is not there.
        writer.save_names(&*self.names.read().map_err(poisoned)?)?;
        writer.details.write_all(&writer.detail_bytes)?;
        writer.detail_bytes.clear();
        writer.rows.write_all(&rows)?;
        self.count.fetch_add(rows.len() / SIZE, Release);
        writer.is_full = residue_platform::files::free_space(&self.folder).is_some_and(|free| free < LEAST_FREE);
        Ok(())
    }

    /// Nothing can be added afterwards, and it can be opened again.
    pub fn finish(&self) -> io::Result<()> {
        self.save(u64::MAX)?;
        if self.writer.lock().map_err(poisoned)?.take().is_some() {
            let mut names = self.names.write().map_err(poisoned)?;
            names.about.lost = self.lost();
            names.about.products = names.about.processes.iter().filter(|process| !process.path.is_empty()).map(|process| (process.path.to_lowercase(), crate::findings::product(&process.path))).map(|(path, about)| (path, [about.original, about.description, about.product, about.company])).collect();
            fs::write(self.folder.join("about.json"), serde_json::to_vec(&names.about)?)?;
        }
        Ok(())
    }

    pub(crate) fn read_rows(&self, from: usize, to: usize) -> Vec<u8> {
        let mut bytes = vec![0; (to - from) * SIZE];
        let mut done = 0;
        while done < bytes.len() {
            #[cfg(windows)]
            let read = self.rows.seek_read(&mut bytes[done..], (from * SIZE + done) as u64);
            #[cfg(unix)]
            let read = self.rows.read_at(&mut bytes[done..], (from * SIZE + done) as u64);
            match read {
                Ok(count) if count > 0 => done += count,
                _ => break,
            }
        }
        bytes.truncate(done / SIZE * SIZE);
        bytes
    }
}

impl Drop for Timeline {
    fn drop(&mut self) {
        if self.is_temporary {
            // Windows deletes the files as soon as the last of us lets go of them.
            if let Ok(mut writer) = self.writer.lock() {
                writer.take();
            }
            for name in ["steps", "names", "stacks", "details", "about.json"] {
                let _ = fs::remove_file(self.folder.join(name));
            }
            // Memory that nobody has searched is closed first.
            if let Ok(mut store) = self.memory.lock() {
                *store = Store::default();
            }
            let _ = fs::remove_dir_all(self.folder.join(crate::memory::FOLDER));
            let _ = fs::remove_dir(&self.folder);
        }
    }
}

impl Writer {
    fn text(&mut self, names: &mut Names, text: &str) -> u32 {
        if let Some(place) = self.text_places.get(text) {
            return *place;
        }
        if self.text_size + text.len() > MOST_NAMES {
            return self.text_places.get("").copied().unwrap_or(0);
        }
        let text: Arc<str> = text.into();
        let place = names.texts.len() as u32;
        self.text_size += text.len();
        names.texts.push(Arc::clone(&text));
        self.text_places.insert(text, place);
        place
    }

    fn stack(&mut self, names: &mut Names, frames: &[u64]) -> u32 {
        const MOST: usize = 2_000_000;
        if let Some(place) = self.stack_places.get(frames) {
            return *place;
        }
        if names.stacks.len() >= MOST {
            return 0;
        }
        let frames: Arc<[u64]> = frames.into();
        let place = names.stacks.len() as u32;
        names.stacks.push(Arc::clone(&frames));
        self.stack_places.insert(frames, place);
        place
    }

    fn detail(&mut self, call: &Call) -> u64 {
        let before = self.detail_bytes.len();
        put(&mut self.detail_bytes, u64::from(call.spec));
        put(&mut self.detail_bytes, call.result);
        // Both times: 0 for the end means that it was written down before.
        put(&mut self.detail_bytes, if call.end == 0 { 0 } else { call.end.saturating_sub(call.start) + 1 });
        for arg in call.args.iter().take(call.count) {
            put(&mut self.detail_bytes, *arg);
        }
        let place = self.details_at + 1;
        self.details_at += (self.detail_bytes.len() - before) as u64;
        place
    }

    fn save_names(&mut self, names: &Names) -> io::Result<()> {
        let mut bytes = Vec::new();
        for text in &names.texts[self.unsaved.0..] {
            put(&mut bytes, text.len() as u64);
            bytes.extend(text.bytes());
        }
        self.names.write_all(&bytes)?;
        bytes.clear();
        for stack in &names.stacks[self.unsaved.1..] {
            put(&mut bytes, stack.len() as u64);
            stack.iter().for_each(|frame| put(&mut bytes, *frame));
        }
        self.stacks.write_all(&bytes)?;
        self.unsaved = (names.texts.len(), names.stacks.len());
        Ok(())
    }
}

// ---- searching

/// The fields whose choices can be picked, in the order of their counts.
const FIELDS: [&str; 5] = ["kind", "action", "process", "source", "result"];
const RESULTS: [&str; 2] = ["ok", "failed"];

fn camel(value: impl Serialize) -> String {
    serde_json::to_value(value).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

impl Participant {
    /// Two processes can have the same name.
    pub(crate) fn label(&self) -> String {
        format!("{} {}", self.name, self.id)
    }
}

/// Which names fit a word. Grows with the names.
struct Matches {
    pattern: Pattern,
    fits: Vec<bool>,
}

impl Matches {
    fn new(wanted: &str) -> Self {
        Self { pattern: Pattern::new(wanted), fits: Vec::new() }
    }

    fn update(&mut self, texts: &[Arc<str>]) {
        let new: Vec<bool> = texts[self.fits.len()..].par_iter().with_min_len(4096).map(|text| self.pattern.fits(text)).collect();
        self.fits.extend(new);
    }
    fn has(&self, name: u32) -> bool {
        self.fits.get(name as usize).copied().unwrap_or(false)
    }
}

enum Check {
    /// One of these choices of a field.
    Choices(usize, Vec<(Pattern, bool)>),
    Target(Vec<Matches>),
    Note(Vec<Matches>),
    Range(&'static str, Vec<(u64, u64)>),
    /// The steps of some findings, in order.
    Finding(Vec<String>, Vec<u32>),
    Never,
}

/// What was found in some steps that follow each other.
#[derive(Clone, Default)]
struct Found {
    fitting: usize,
    counts: [Vec<usize>; FIELDS.len()],
    seconds: BTreeMap<u32, usize>,
}

/// A search with what it found so far.
pub(crate) struct Scan {
    search: String,
    filters: Vec<Filter>,
    /// All of them must appear somewhere.
    words: Vec<Word>,
    /// Each stands for a different field, or for something that must not be.
    checks: Vec<Check>,
    /// For each check, whether it must not fit.
    nots: Vec<bool>,
    chunks: Vec<Found>,
    /// Steps it has looked at.
    seen: usize,
}

/// It can be in a name or in one of the choices.
struct Word {
    names: Matches,
    fields: [Vec<bool>; FIELDS.len()],
    is_not: bool,
}

/// The choices of all fields, as they are right now.
fn choices(names: &Names) -> [Vec<String>; FIELDS.len()] {
    [
        Group::ALL.iter().map(camel).collect(),
        Action::ALL.iter().map(camel).collect(),
        names.about.processes.iter().map(Participant::label).collect(),
        Origin::ALL.iter().map(camel).collect(),
        RESULTS.iter().map(|name| (*name).to_owned()).collect(),
    ]
}

fn places(slot: &Slot) -> [usize; FIELDS.len()] {
    let action = slot.action();
    [action.group() as usize, action as usize, usize::from(slot.process), usize::from(slot.origin & !HAS_FAILED), usize::from(slot.origin & HAS_FAILED != 0)]
}

impl Scan {
    fn new(query: &Query) -> Self {
        let mut scan = Self { search: query.search.clone(), filters: query.filters.clone(), words: Vec::new(), checks: Vec::new(), nots: Vec::new(), chunks: Vec::new(), seen: 0 };
        let mut wishes: Vec<(String, bool, Vec<(String, bool)>)> = Vec::new();
        // The same field twice means one or the other, but neither of them after a "-".
        let mut wish = |field: &str, value: &str, is_exact: bool, is_not: bool| {
            let (field, value) = (field.to_lowercase(), (value.to_lowercase(), is_exact));
            match wishes.iter_mut().find(|(known, not, _)| *known == field && *not == is_not) {
                Some((_, _, values)) => values.push(value),
                None => wishes.push((field, is_not, vec![value])),
            }
        };
        query.filters.iter().for_each(|filter| wish(&filter.field, &filter.value, true, false));
        for piece in pieces(&query.search) {
            match piece.text.split_once(':') {
                Some((field, value)) if !value.is_empty() && (FIELDS.iter().chain(&["path", "target", "note", "time", "size", "thread", "finding"]).any(|known| known.eq_ignore_ascii_case(field))) => wish(field, value, false, piece.is_not),
                _ => scan.words.push(Word { names: Matches::new(&piece.text), fields: Default::default(), is_not: piece.is_not }),
            }
        }
        for (field, is_not, values) in wishes {
            scan.nots.push(is_not);
            let matches = |values: Vec<(String, bool)>| values.into_iter().map(|(wanted, _)| Matches::new(&wanted)).collect();
            let range = |name| Check::Range(name, values.iter().filter_map(|(value, _)| amount(value)).collect());
            scan.checks.push(match field.as_str() {
                "path" | "target" => Check::Target(matches(values)),
                "note" => Check::Note(matches(values)),
                "finding" => Check::Finding(values.into_iter().map(|(id, _)| id).collect(), Vec::new()),
                "time" => range("time"),
                "size" => range("size"),
                "thread" => range("thread"),
                other => FIELDS.iter().position(|known| *known == other).map_or(Check::Never, |place| Check::Choices(place, values.into_iter().map(|(value, is_exact)| (Pattern::new(&value), is_exact)).collect())),
            });
        }
        scan
    }

    fn is_for(&self, query: &Query) -> bool {
        self.search == query.search && self.filters == query.filters
    }

    /// Looks at everything that came since the last time.
    fn update(&mut self, timeline: &Timeline, names: &Names) -> Rules {
        let choices = choices(names);
        for word in &mut self.words {
            word.names.update(&names.texts);
            for (fits, choices) in word.fields.iter_mut().zip(&choices) {
                *fits = choices.iter().map(|choice| word.names.pattern.fits(choice)).collect();
            }
        }
        let mut allowed = Vec::new();
        for check in &mut self.checks {
            match check {
                Check::Target(all) | Check::Note(all) => all.iter_mut().for_each(|one| one.update(&names.texts)),
                Check::Finding(ids, steps) => {
                    *steps = timeline.marks.lock().ok().and_then(|marks| marks.as_ref().map(|marks| ids.iter().flat_map(|id| marks.steps(id)).collect())).unwrap_or_default();
                    steps.sort_unstable();
                }
                Check::Choices(field, values) => {
                    allowed.push(choices[*field].iter().map(|choice| values.iter().any(|(value, is_exact)| if *is_exact { choice.to_lowercase() == value.wanted() } else { choice_fits(FIELDS[*field], choice, value) })).collect());
                    continue;
                }
                _ => {}
            }
            allowed.push(Vec::new());
        }
        let rules = Rules { allowed };
        let count = timeline.len();
        // The last one may have been incomplete.
        self.chunks.truncate(if self.chunks.is_empty() { 0 } else { self.chunks.len() - 1 });
        let new: Vec<Found> = (self.chunks.len()..count.div_ceil(CHUNK)).into_par_iter().map(|chunk| {
            let mut found = Found::default();
            let (from, to) = (chunk * CHUNK, ((chunk + 1) * CHUNK).min(count));
            for (place, bytes) in timeline.read_rows(from, to).chunks_exact(SIZE).enumerate() {
                self.look(&rules, from + place, &Slot::read(bytes), &mut found);
            }
            found
        }).collect();
        self.chunks.extend(new);
        self.seen = count;
        rules
    }

    fn has_words(&self, slot: &Slot) -> bool {
        self.words.iter().all(|word| {
            let is_there = word.names.has(slot.target) || word.names.has(slot.note) || places(slot).iter().zip(&word.fields).any(|(place, fits)| fits.get(*place).copied().unwrap_or(false));
            is_there != word.is_not
        })
    }

    fn passes(&self, rules: &Rules, index: usize, place: usize, slot: &Slot) -> bool {
        let fits = match &self.checks[index] {
            Check::Choices(field, _) => rules.allowed[index].get(places(slot)[*field]).copied().unwrap_or(false),
            Check::Target(any) => any.iter().any(|one| one.has(slot.target)),
            Check::Note(any) => any.iter().any(|one| one.has(slot.note)),
            Check::Range(name, ranges) => {
                let value = match *name {
                    "time" => u64::from(slot.seconds()),
                    "size" => slot.amount,
                    _ => u64::from(slot.thread),
                };
                ranges.iter().any(|(least, most)| (*least..=*most).contains(&value))
            }
            Check::Finding(_, steps) => steps.binary_search(&(place as u32)).is_ok(),
            Check::Never => false,
        };
        fits != self.nots[index]
    }

    fn fits(&self, rules: &Rules, place: usize, slot: &Slot) -> bool {
        self.has_words(slot) && (0..self.checks.len()).all(|index| self.passes(rules, index, place, slot))
    }

    /// Counts it where it belongs. A menu shows its own other choices too, so that one can change one's mind.
    fn look(&self, rules: &Rules, place: usize, slot: &Slot, found: &mut Found) {
        if !self.has_words(slot) {
            return;
        }
        let mut missed = (0..self.checks.len()).filter(|index| !self.passes(rules, *index, place, slot));
        let first = missed.next();
        if missed.next().is_some() {
            return;
        }
        let places = places(slot);
        let mut count = |field: usize| {
            let counts = &mut found.counts[field];
            if counts.len() <= places[field] {
                counts.resize(places[field] + 1, 0);
            }
            counts[places[field]] += 1;
        };
        match first.map(|index| &self.checks[index]) {
            None => {
                (0..FIELDS.len()).for_each(&mut count);
                found.fitting += 1;
                *found.seconds.entry(slot.seconds()).or_default() += 1;
            }
            Some(Check::Choices(field, _)) => count(*field),
            Some(Check::Range("time", _)) => *found.seconds.entry(slot.seconds()).or_default() += 1,
            Some(_) => {}
        }
    }
}

/// Which choices are wanted, for each check.
struct Rules {
    allowed: Vec<Vec<bool>>,
}

/// One step with everything that is known about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    /// "ntdll.dll!NtCreateFile"
    pub call: Option<String>,
    pub args: Vec<(String, String)>,
    pub result: Option<String>,
    /// Microseconds.
    pub took: Option<u64>,
    /// "app.exe!function+0x12", the closest first.
    pub stack: Vec<String>,
    /// What the value was set to, where programs are started from.
    pub data: Option<String>,
    pub action: Action,
    /// Such as "app.exe 77".
    pub process: String,
    pub target: String,
    pub note: String,
}

impl Timeline {
    fn with_scan<T>(&self, query: &Query, then: impl FnOnce(&Scan, &Rules, &Names) -> T) -> Option<T> {
        const KEPT: usize = 4;
        let mut scans = self.scans.lock().ok()?;
        let mut scan = match scans.iter().position(|scan| scan.is_for(query)) {
            Some(place) => scans.remove(place),
            None => Scan::new(query),
        };
        let names = self.names.read().ok()?;
        let rules = scan.update(self, &names);
        let answer = then(&scan, &rules, &names);
        scans.push(scan);
        if scans.len() > KEPT {
            scans.remove(0);
        }
        Some(answer)
    }

    /// Fitting steps with their places, without the first `skip`.
    fn some(&self, scan: &Scan, rules: &Rules, mut skip: usize, most: usize, is_descending: bool) -> Vec<(usize, Slot)> {
        let mut found = Vec::new();
        let count = scan.chunks.len();
        for chunk in (0..count).map(|chunk| if is_descending { count - 1 - chunk } else { chunk }) {
            let fitting = scan.chunks[chunk].fitting;
            if fitting <= skip {
                skip -= fitting;
                continue;
            }
            let start = chunk * CHUNK;
            let bytes = self.read_rows(start, (start + CHUNK).min(scan.seen));
            let mut here: Vec<(usize, Slot)> = bytes.chunks_exact(SIZE).enumerate().map(|(index, bytes)| (start + index, Slot::read(bytes))).filter(|(place, slot)| scan.fits(rules, *place, slot)).collect();
            if is_descending {
                here.reverse();
            }
            found.extend(here.into_iter().skip(skip).take(most - found.len()));
            skip = 0;
            if found.len() == most {
                break;
            }
        }
        found
    }

    /// Calls `job` with every fitting step, in order. Nothing in it may ask for the names again.
    pub(crate) fn each(&self, query: &Query, mut job: impl FnMut(usize, &Slot, &Names)) {
        const AT_ONCE: usize = 16;
        self.with_scan(query, |scan, rules, names| {
            let fitting: Vec<usize> = (0..scan.chunks.len()).filter(|chunk| scan.chunks[*chunk].fitting > 0).collect();
            for some in fitting.chunks(AT_ONCE) {
                let found: Vec<Vec<(usize, Slot)>> = some.par_iter().map(|chunk| {
                    let start = chunk * CHUNK;
                    self.read_rows(start, (start + CHUNK).min(scan.seen)).chunks_exact(SIZE).enumerate().map(|(index, bytes)| (start + index, Slot::read(bytes))).filter(|(place, slot)| scan.fits(rules, *place, slot)).collect()
                }).collect();
                found.iter().flatten().for_each(|(place, slot)| job(*place, slot, names));
            }
        });
    }

    /// Who did something with these files, and what, each once and in the order of the first time.
    pub fn touched(&self, paths: &[String]) -> Vec<Vec<(String, Action)>> {
        let wanted: HashMap<String, usize> = paths.iter().enumerate().map(|(place, path)| (path.to_lowercase(), place)).collect();
        let mut found = vec![Vec::new(); paths.len()];
        // Most texts are seen again and again.
        let mut known: HashMap<u32, Option<usize>> = HashMap::new();
        self.each(&Query::default(), |_, slot, names| {
            if slot.action().group() != Group::Files || !slot.is_ok() {
                return;
            }
            for text in [slot.target, slot.note] {
                let place = *known.entry(text).or_insert_with(|| names.texts.get(text as usize).and_then(|text| wanted.get(&text.to_lowercase()).copied()));
                if let Some(own) = place.map(|place| &mut found[place]) {
                    let step = (names.about.processes.get(usize::from(slot.process)).map(Participant::label).unwrap_or_default(), slot.action());
                    if !own.contains(&step) {
                        own.push(step);
                    }
                }
            }
        });
        found
    }

    /// Microseconds from the start to the last step.
    pub fn length(&self) -> u64 {
        self.len().checked_sub(1).map(|last| self.read_rows(last, last + 1)).filter(|bytes| !bytes.is_empty()).map_or(0, |bytes| Slot::read(&bytes).time / (PER_SECOND / 1_000_000))
    }

    /// Copies a finished one to another folder, where it stays.
    pub fn copy(&self, to: &Path) -> io::Result<()> {
        self.finish()?;
        let has_room = residue_platform::files::free_space(to).is_none_or(|free| free > LEAST_FREE + size_of(&self.folder));
        if !has_room {
            return Err(io::Error::other("Not enough room on the disk"));
        }
        copy_folder(&self.folder, to)
    }

    pub fn page(&self, query: &Query) -> Option<Page> {
        self.with_scan(query, |scan, rules, names| {
            let fitting: usize = scan.chunks.iter().map(|chunk| chunk.fitting).sum();
            let start = query.start.min(fitting.saturating_sub(1)) / PAGE * PAGE;
            let rows = self.some(scan, rules, start, PAGE, query.descending).into_iter().map(|(index, slot)| Row { index, data: show(&slot, names) }).collect();
            let facets = FIELDS.iter().zip(choices(names)).enumerate().map(|(field, (name, choices))| {
                let mut choices: Vec<Choice> = choices.into_iter().enumerate().map(|(place, value)| Choice { value, count: scan.chunks.iter().map(|chunk| chunk.counts[field].get(place).copied().unwrap_or(0)).sum() }).filter(|choice| choice.count > 0).collect();
                choices.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
                let different = choices.len();
                choices.truncate(MOST_CHOICES);
                Facet { field: (*name).to_owned(), choices, different }
            }).collect();
            let last = scan.seen.checked_sub(1).map(|last| self.read_rows(last, last + 1)).filter(|bytes| !bytes.is_empty()).map_or(0, |bytes| Slot::read(&bytes).seconds());
            let step = last / BARS + 1;
            let mut bars = vec![0; (last / step + 1) as usize];
            for (at, count) in scan.chunks.iter().flat_map(|chunk| &chunk.seconds) {
                if let Some(bar) = bars.get_mut((at / step) as usize) {
                    *bar += count;
                }
            }
            Page { total: scan.seen, fitting, start, rows, facets, timeline: Some(Bars { step, bars }) }
        })
    }

    /// The places of what fits, at most a million.
    pub fn indexes(&self, query: &Query) -> Option<Vec<usize>> {
        self.with_scan(query, |scan, rules, _| self.some(scan, rules, 0, 1_000_000, query.descending).into_iter().map(|(index, _)| index).collect())
    }

    /// One line for each step, at most a million. Only the picked ones, or everything that fits if none are.
    pub fn text(&self, query: &Query, picked: &[usize]) -> Option<String> {
        self.with_scan(query, |scan, rules, names| {
            let slots: Vec<Slot> = if picked.is_empty() {
                self.some(scan, rules, 0, 1_000_000, query.descending).into_iter().map(|(_, slot)| slot).collect()
            } else {
                picked.iter().filter(|index| **index < self.len()).filter_map(|index| Some(Slot::read(self.read_rows(*index, index + 1).get(..SIZE)?))).collect()
            };
            let mut text = String::new();
            for slot in slots {
                let (process, name) = (names.about.processes.get(usize::from(slot.process)).map(Participant::label).unwrap_or_default(), |place: u32| names.texts.get(place as usize).map_or("", |text| text).replace(['\t', '\r', '\n'], " "));
                let line = [format!("{:.6}", slot.time as f64 / PER_SECOND as f64), process, slot.thread.to_string(), camel(slot.action()), name(slot.target), name(slot.note), slot.amount.to_string(), RESULTS[usize::from(slot.origin & HAS_FAILED != 0)].to_owned()];
                text.push_str(&line.join("\t"));
                text.push_str("\r\n");
            }
            text
        })
    }

    pub fn detail(&self, index: usize) -> Option<Detail> {
        let bytes = (index < self.len()).then(|| self.read_rows(index, index + 1))?;
        let slot = Slot::read(bytes.get(..SIZE)?);
        let names = self.names.read().ok()?;
        let modules = names.about.modules.get(usize::from(slot.process))?;
        let mut known = HashMap::new();
        let stack = names.stacks.get(slot.stack as usize).map(|stack| stack.iter().map(|frame| place_of(modules, &mut known, *frame, self.is_foreign)).collect()).unwrap_or_default();
        let data = (slot.action() == Action::SetValue).then(|| names.about.data.get(&(slot.target, slot.note)).cloned()).flatten();
        let text = |place: u32| names.texts.get(place as usize).map(|text| text.to_string()).unwrap_or_default();
        let mut detail = Detail {
            call: None, args: vec![], result: None, took: None, stack, data, action: slot.action(),
            process: names.about.processes.get(usize::from(slot.process)).map(Participant::label).unwrap_or_default(), target: text(slot.target), note: text(slot.note),
        };
        if slot.detail == 0 {
            return Some(detail);
        }
        let mut bytes = [0; 256];
        #[cfg(windows)]
        let count = self.details.seek_read(&mut bytes, slot.detail - 1).ok()?;
        #[cfg(unix)]
        let count = self.details.read_at(&mut bytes, slot.detail - 1).ok()?;
        let mut bytes = &bytes[..count];
        let spec = SPECS.get(take(&mut bytes)? as usize);
        let (result, took) = (take(&mut bytes)?, take(&mut bytes)?);
        if let Some(spec) = spec {
            detail.call = Some(format!("{}!{}", spec.module, spec.name));
            for (name, kind) in spec.args {
                let value = take(&mut bytes)?;
                detail.args.extend(argument(*kind, value).map(|value| ((*name).to_owned(), value)));
            }
            detail.result = (took != 0).then(|| if result > 9 { format!("{:#x}", result as u32) } else { result.to_string() });
            detail.took = took.checked_sub(1).map(|ticks| ticks.saturating_mul(1_000_000) / residue_platform::probe::ticks_per_second());
        }
        Some(detail)
    }
}

pub(crate) fn size_of(folder: &Path) -> u64 {
    fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|entry| Some((entry.path(), entry.metadata().ok()?))).map(|(path, about)| if about.is_dir() { size_of(&path) } else { about.len() }).sum()
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let to = to.join(entry.file_name());
        if entry.file_type()?.is_dir() { copy_folder(&entry.path(), &to)? } else { fs::copy(entry.path(), to)?; }
    }
    Ok(())
}

pub(crate) fn show(slot: &Slot, names: &Names) -> serde_json::Value {
    let text = |place: u32| names.texts.get(place as usize).map_or("", |text| text);
    let process = names.about.processes.get(usize::from(slot.process));
    json!({
        "time": slot.time / 10,
        "process": process.map_or("", |process| &process.name), "id": process.map_or(0, |process| process.id), "thread": slot.thread,
        "kind": slot.action().group(), "action": slot.action(), "target": text(slot.target), "note": text(slot.note), "size": slot.amount,
        "isOk": slot.origin & HAS_FAILED == 0, "source": Origin::ALL.get(usize::from(slot.origin & !HAS_FAILED)),
    })
}

/// The library an address lies in, and the closest name before it.
fn place_of(modules: &[Module], known: &mut HashMap<String, BTreeMap<u32, String>>, address: u64, is_foreign: bool) -> String {
    // A library can be loaded again somewhere else. The last one counts.
    let Some(module) = modules.iter().rev().find(|module| (module.base..module.base.saturating_add(module.size)).contains(&address)) else { return format!("{address:#x}") };
    let (name, distance) = (residue_core::path::name(&module.path), address - module.base);
    let functions = known.entry(module.path.clone()).or_insert_with(|| if is_foreign { BTreeMap::new() } else { residue_analyze::functions_of(&module.path) });
    match functions.range(..=distance as u32).next_back() {
        Some((start, function)) => format!("{name}!{function}+{:#x}", distance - u64::from(*start)),
        None => format!("{name}+{distance:#x}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("RSTest_Timeline_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    fn app(id: u32) -> Participant {
        Participant { id, parent: 0, name: "app.exe".into(), path: r"C:\app.exe".into(), depth: Depth::Whole, unwatched: vec![], exit: None, via: None }
    }

    fn add(timeline: &Timeline, process: u16, steps: impl IntoIterator<Item = (u64, Step)>) {
        timeline.write(|add| steps.into_iter().for_each(|(time, step)| add(New { time, process, thread: 7, origin: Origin::App, step, call: None }))).unwrap();
    }

    fn query(search: &str, filters: &[(&str, &str)], start: usize) -> Query {
        Query { search: search.into(), filters: filters.iter().map(|(field, value)| Filter { field: (*field).into(), value: (*value).into() }).collect(), start, ..Query::default() }
    }

    fn count(page: &Page, field: &str, value: &str) -> usize {
        page.facets.iter().find(|facet| facet.field == field).and_then(|facet| facet.choices.iter().find(|choice| choice.value == value)).map_or(0, |choice| choice.count)
    }

    #[test]
    fn keeps_order_and_can_be_opened_again() {
        let folder = folder("order");
        let timeline = Timeline::create(&folder, false).unwrap();
        let process = timeline.join(app(10)).unwrap();
        add(&timeline, process, [(30, Step::new(Action::WroteFile, "c")), (10, Step::new(Action::OpenedFile, "a")), (20, Step::new(Action::OpenedFile, "b")), (90, Step::new(Action::Ended, ""))]);
        timeline.save(50).unwrap();
        assert_eq!(timeline.len(), 3, "later ones wait");
        timeline.set_lost(4);
        timeline.finish().unwrap();
        let before = timeline.page(&Query::default()).unwrap();
        assert_eq!(before.rows.iter().map(|row| row.data["target"].as_str().unwrap()).collect::<String>(), "abc");
        let again = Timeline::open(&folder).unwrap();
        assert_eq!((again.page(&Query::default()).unwrap(), again.lost(), again.processes()), (before, 4, timeline.processes()));
        drop((timeline, again));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn finds_and_counts_like_the_other_tables() {
        let folder = folder("search");
        let timeline = Timeline::create(&folder, true).unwrap();
        let (one, two) = (timeline.join(app(10)).unwrap(), timeline.join(app(11)).unwrap());
        // More than one part, so that the edges are tested too.
        let steps = |from: u64| (from..from + 100_000).map(|n| (n * 1000, Step { amount: n % 10, is_ok: n % 4 != 0, ..Step::new(if n % 2 == 0 { Action::OpenedFile } else { Action::SetValue }, format!("C:\\RSTest\\{}", n % 1000)) }));
        add(&timeline, one, steps(0));
        timeline.save(u64::MAX).unwrap();
        let page = timeline.page(&query("", &[("kind", "files")], 0)).unwrap();
        assert_eq!((page.total, page.fitting, count(&page, "kind", "files"), count(&page, "kind", "registry")), (100_000, 50_000, 50_000, 50_000), "a menu shows what else could be picked");
        assert_eq!(count(&page, "action", "setValue"), 0);
        // The same search again after more came.
        add(&timeline, two, steps(100_000));
        timeline.save(u64::MAX).unwrap();
        let page = timeline.page(&query("", &[("kind", "files")], 0)).unwrap();
        assert_eq!((page.total, page.fitting, count(&page, "process", "app.exe 11"), count(&page, "result", "failed")), (200_000, 100_000, 50_000, 50_000));
        for (search, fitting) in [(r"rstest\999", 200), ("target:rstest\\5 action:opened", 11_000), ("process:11 size:9", 10_000), ("nothing", 0), ("time:0", 10_000), ("result:ok", 150_000), (r"target:c:\*\99", 200), ("target:99*", 0), ("process:app*.exe", 200_000), ("process:*1", 100_000), ("-process:11", 100_000), ("-result:ok", 50_000), (r"rstest -action:open", 100_000), ("action:write", 100_000), ("action:write -size:9 -size:1", 60_000), ("action:read", 0)] {
            assert_eq!(timeline.page(&query(search, &[], 0)).unwrap().fitting, fitting, "{search}");
        }
        let (forward, mut back) = (query("target:999", &[], 0), query("target:999", &[], 0));
        back.descending = true;
        let (forward, mut back) = (timeline.indexes(&forward).unwrap(), timeline.indexes(&back).unwrap());
        back.reverse();
        assert_eq!((forward.len(), &forward), (200, &back));
        // Pages follow each other without a hole.
        let all = timeline.indexes(&query("action:set", &[], 0)).unwrap();
        for start in [0, PAGE, 32_768 / PAGE * PAGE, 70_000 / PAGE * PAGE] {
            let page = timeline.page(&query("action:set", &[], start)).unwrap();
            assert_eq!(page.rows.iter().map(|row| row.index).collect::<Vec<_>>(), all[start..start + page.rows.len()]);
        }
        drop(timeline);
        assert!(!folder.exists(), "a temporary one leaves nothing behind");
    }

    #[test]
    fn a_damaged_one_is_refused() {
        let folder = folder("damaged");
        let timeline = Timeline::create(&folder, false).unwrap();
        let process = timeline.join(app(1)).unwrap();
        add(&timeline, process, [(1, Step::new(Action::OpenedFile, "some name"))]);
        timeline.finish().unwrap();
        drop(timeline);
        let names = fs::read(folder.join("names")).unwrap();
        fs::write(folder.join("names"), &names[..names.len() - 3]).unwrap();
        assert!(Timeline::open(&folder).is_err());
        fs::write(folder.join("names"), []).unwrap();
        // Steps that point to nothing are shown without a name.
        assert_eq!(Timeline::open(&folder).unwrap().page(&Query::default()).unwrap().rows[0].data["target"], "");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn written_leaves_out_pipes() {
        let folder = folder("pipes");
        let timeline = Timeline::create(&folder, false).unwrap();
        let file = folder.join("RSTest_real.txt");
        fs::write(&file, b"ok").unwrap();
        let process = timeline.join(app(1)).unwrap();
        add(&timeline, process, [(1, Step::new(Action::WroteFile, r"\\.\pipe\wkssvc")), (2, Step::new(Action::WroteFile, file.to_string_lossy()))]);
        timeline.save(u64::MAX).unwrap();
        assert_eq!(timeline.written(), vec![file]);
        drop(timeline);
        fs::remove_dir_all(folder).unwrap();
    }
}
