//! Who started, changed or used whom, and everything that is linked to one thing. Made from the timeline alone, so it
//! also works for old recordings. Each pass only looks at what is new.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
};

use rayon::prelude::*;
use residue_core::{path, steps::{Action, Group}};
use residue_platform::registry;
use serde::Serialize;
use ts_rs::TS;

use crate::timeline::{Depth, Names, SIZE, Slot, Timeline};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum NodeKind {
    Process,
    /// Found by comparing, by nobody in particular.
    Unknown,
    Service,
    Task,
    Wmi,
    Com,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EdgeKind {
    Started,
    /// Memory written or changed there, a thread or a call started there.
    Injected,
    /// One wrote a file that the other used.
    File,
    Pipe,
    /// Work that a part of Windows does for it.
    Handed,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
    pub name: String,
    /// Its number, if it is a process.
    pub process: Option<u32>,
    pub path: String,
    /// Its command line.
    pub line: String,
    pub depth: Option<Depth>,
    pub exit: Option<u32>,
    /// Microseconds since the start.
    #[ts(type = "number")]
    pub began: u64,
    #[ts(type = "number | null")]
    pub ended: Option<u64>,
    pub steps: usize,
    pub kinds: Vec<(Group, usize)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub kind: EdgeKind,
    pub count: usize,
    /// Some of what it is about.
    pub examples: Vec<String>,
    /// The first step it comes from.
    pub step: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Nodes that are not shown because there are too many.
    pub left_out: usize,
}

const MOST_NODES: usize = 2000;
const MOST_EXAMPLES: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum End {
    Process(u16),
    /// A part of Windows, by the number of its name.
    Part(NodeKind, u32),
}

#[derive(Default)]
struct Meeting {
    count: usize,
    examples: Vec<u32>,
    step: usize,
}

#[derive(Default, Clone)]
struct Doing {
    steps: usize,
    kinds: [usize; Group::ALL.len()],
    first: Option<u64>,
    last: Option<u64>,
    line: u32,
}

/// What is known so far.
#[derive(Default)]
pub(crate) struct Digest {
    seen: usize,
    processes: Vec<Doing>,
    edges: HashMap<(End, End, EdgeKind), Meeting>,
    /// Names without regard to case, for what was made: files and pipes, and who made them.
    made: HashMap<String, Vec<u16>>,
    /// Which process has a number right now. Windows uses numbers again.
    numbers: HashMap<u32, u16>,
    begun: usize,
}

impl Digest {
    pub(crate) fn seen(&self) -> usize {
        self.seen
    }

    /// When a process began and ended, in 100 ns.
    pub(crate) fn span(&self, place: usize) -> (Option<u64>, Option<u64>) {
        self.processes.get(place).map_or((None, None), |doing| (doing.first, doing.last))
    }

    /// The number of the command line of a process.
    pub(crate) fn line(&self, place: usize) -> u32 {
        self.processes.get(place).map_or(0, |doing| doing.line)
    }

    pub(crate) fn update(&mut self, timeline: &Timeline, names: &Names) {
        const AT_ONCE: usize = 1 << 16;
        let count = timeline.len();
        let processes = &names.about.processes;
        self.processes.resize(processes.len(), Doing::default());
        for (place, process) in processes.iter().enumerate().skip(self.begun) {
            self.numbers.insert(process.id, place as u16);
        }
        self.begun = processes.len();
        while self.seen < count {
            let end = (self.seen + AT_ONCE).min(count);
            let bytes = timeline.read_rows(self.seen, end);
            if bytes.is_empty() {
                return;
            }
            for bytes in bytes.chunks_exact(SIZE) {
                self.look(names, self.seen, &Slot::read(bytes));
                self.seen += 1;
            }
        }
    }

    fn look(&mut self, names: &Names, step: usize, slot: &Slot) {
        use Action::*;
        let (action, own) = (slot.action(), slot.process);
        let Some(doing) = self.processes.get_mut(usize::from(own)) else { return };
        doing.steps += 1;
        doing.kinds[action.group() as usize] += 1;
        doing.first.get_or_insert(slot.time);
        if action == Ended {
            doing.last = Some(slot.time);
        }
        if !slot.is_ok() {
            return;
        }
        let text = |place: u32| names.texts.get(place as usize).map_or("", |text| &**text);
        let target = text(slot.target);
        let me = End::Process(own);
        let is_pipe = target.starts_with(r"\\.\pipe\");
        match action {
            CreatedFile | WroteFile | RenamedFile | LinkedFile | CreatedPipe => {
                let is_known = self.made.get(target).is_some_and(|makers| makers.contains(&own));
                if !is_known {
                    let makers = self.made.entry(target.to_lowercase()).or_default();
                    if !makers.contains(&own) {
                        makers.push(own);
                    }
                }
            }
            OpenedFile | ReadFile | Loaded => {
                // Most files belong to nobody here, and most names are in lower case nowhere. So look only if there is anything.
                if !self.made.is_empty() {
                    self.used(target, own, if is_pipe { EdgeKind::Pipe } else { EdgeKind::File }, slot.target, step);
                }
            }
            StartedProcess => {
                self.used(target, own, EdgeKind::File, slot.target, step);
                if let Some(child) = self.child(names, slot) {
                    if let Some(doing) = self.processes.get_mut(usize::from(child)) {
                        doing.line = slot.note;
                        doing.first.get_or_insert(slot.time);
                    }
                    self.meet(me, End::Process(child), EdgeKind::Started, slot.target, step);
                }
            }
            WroteMemory | ChangedMemory | StartedThreadThere | QueuedCallThere => {
                let id = target.rsplit([' ', '#']).next().and_then(|id| id.parse::<u32>().ok());
                if let Some(other) = id.and_then(|id| self.numbers.get(&id)).copied().filter(|other| *other != own) {
                    self.meet(me, End::Process(other), EdgeKind::Injected, slot.target, step);
                }
            }
            CreatedService | StartedService | ControlledService | ChangedService | DeletedService => self.meet(me, End::Part(NodeKind::Service, slot.target), EdgeKind::Handed, slot.note, step),
            CreatedTask | ChangedTask | DeletedTask => self.meet(me, End::Part(NodeKind::Task, slot.target), EdgeKind::Handed, slot.note, step),
            UsedTasks => self.meet(me, End::Part(NodeKind::Task, 0), EdgeKind::Handed, 0, step),
            UsedWmi => self.meet(me, End::Part(NodeKind::Wmi, 0), EdgeKind::Handed, 0, step),
            AskedWmi => self.meet(me, End::Part(NodeKind::Wmi, 0), EdgeKind::Handed, slot.target, step),
            UsedObject => self.meet(me, End::Part(NodeKind::Com, slot.target), EdgeKind::Handed, 0, step),
            _ => {}
        }
    }

    /// The process that a step started: the first with that number that is not older.
    fn child(&self, names: &Names, slot: &Slot) -> Option<u16> {
        let id = u32::try_from(slot.amount).ok()?;
        let parent = names.about.processes.get(usize::from(slot.process))?.id;
        let of_parent = |place: usize| self.processes.get(place).is_some_and(|doing| doing.line == 0);
        names.about.processes.iter().enumerate().position(|(place, process)| process.id == id && process.parent == parent && of_parent(place)).map(|place| place as u16)
    }

    fn used(&mut self, target: &str, own: u16, kind: EdgeKind, name: u32, step: usize) {
        let makers: Vec<u16> = self.made.get(&target.to_lowercase()).map(|makers| makers.iter().copied().filter(|maker| *maker != own).take(8).collect()).unwrap_or_default();
        for maker in makers {
            self.meet(End::Process(maker), End::Process(own), kind, name, step);
        }
    }

    fn meet(&mut self, from: End, to: End, kind: EdgeKind, example: u32, step: usize) {
        let meeting = self.edges.entry((from, to, kind)).or_insert_with(|| Meeting { step, ..Meeting::default() });
        meeting.count += 1;
        if example != 0 && meeting.examples.len() < MOST_EXAMPLES && !meeting.examples.contains(&example) {
            meeting.examples.push(example);
        }
    }

    pub(crate) fn graph(&self, names: &Names) -> Graph {
        let text = |place: u32| names.texts.get(place as usize).map_or("", |text| &**text);
        let about = &names.about.processes;
        let mut nodes: Vec<Node> = about.iter().zip(&self.processes).enumerate().map(|(place, (process, doing))| Node {
            id: process_id(place as u16),
            kind: if process.id == 0 { NodeKind::Unknown } else { NodeKind::Process },
            name: process.name.clone(), process: Some(process.id).filter(|id| *id != 0), path: process.path.clone(), line: text(doing.line).to_owned(), depth: Some(process.depth.clone()), exit: process.exit,
            began: doing.first.unwrap_or(0) / 10, ended: doing.last.map(|time| time / 10), steps: doing.steps,
            kinds: Group::ALL.iter().copied().zip(doing.kinds).filter(|(_, count)| *count > 0).collect(),
        }).collect();
        let left_out = nodes.len().saturating_sub(MOST_NODES);
        nodes.truncate(MOST_NODES);
        let mut edges: BTreeMap<(String, String, EdgeKind), Edge> = BTreeMap::new();
        let mut parts = BTreeMap::new();
        for ((from, to, kind), meeting) in &self.edges {
            let id = |end: &End| match end {
                End::Process(place) => (usize::from(*place) < MOST_NODES).then(|| process_id(*place)),
                End::Part(kind, name) => part(*kind, text(*name)).map(|(id, node)| {
                    parts.entry(id.clone()).or_insert(node);
                    id
                }),
            };
            let mut id = id;
            let (Some(from), Some(to)) = (id(from), id(to)) else { continue };
            let edge = edges.entry((from.clone(), to.clone(), *kind)).or_insert_with(|| Edge { from, to, kind: *kind, count: 0, examples: vec![], step: meeting.step });
            edge.count += meeting.count;
            edge.step = edge.step.min(meeting.step);
            edge.examples.extend(meeting.examples.iter().map(|name| text(*name).to_owned()));
            edge.examples.truncate(MOST_EXAMPLES);
        }
        // Whoever ran before the first call was seen has a parent too, and so has what a part of Windows started for the app.
        for (place, process) in about.iter().enumerate().take(MOST_NODES) {
            let to = process_id(place as u16);
            if edges.keys().any(|(_, known, kind)| *known == to && *kind == EdgeKind::Started) {
                continue;
            }
            let Some(parent) = about.iter().take(place).rposition(|other| other.id == process.parent && process.parent != 0) else { continue };
            let from = process_id(parent as u16);
            let kind = if process.via.is_some() { EdgeKind::Handed } else { EdgeKind::Started };
            edges.insert((from.clone(), to.clone(), kind), Edge { from, to, kind, count: 1, examples: process.via.iter().cloned().collect(), step: 0 });
        }
        nodes.extend(parts.into_values());
        Graph { nodes, edges: edges.into_values().collect(), left_out }
    }
}

fn process_id(place: u16) -> String {
    format!("process:{place}")
}

/// A part of Windows as a node. COM only counts when a program of its own does the work.
fn part(kind: NodeKind, name: &str) -> Option<(String, Node)> {
    let (id, name) = match kind {
        NodeKind::Service => (format!("service:{}", name.to_lowercase()), if name.is_empty() { "A service".into() } else { name.to_owned() }),
        NodeKind::Task => (format!("task:{}", name.to_lowercase()), if name.is_empty() { "Task Scheduler".into() } else { name.trim_start_matches('\\').to_owned() }),
        NodeKind::Wmi => ("wmi".to_owned(), "WMI".to_owned()),
        NodeKind::Com => (format!("com:{name}"), server(name)?),
        NodeKind::Process | NodeKind::Unknown => return None,
    };
    Some((id.clone(), Node { id, kind, name, process: None, path: String::new(), line: String::new(), depth: None, exit: None, began: 0, ended: None, steps: 0, kinds: vec![] }))
}

/// The name of a COM class whose work is done by another program.
fn server(class: &str) -> Option<String> {
    static KNOWN: LazyLock<Mutex<HashMap<String, Option<String>>>> = LazyLock::new(Mutex::default);
    KNOWN.lock().ok()?.entry(class.to_owned()).or_insert_with(|| {
        let key = format!(r"HKLM\SOFTWARE\Classes\CLSID\{class}");
        let app = registry::text(&key, "AppID").map(|app| format!(r"HKLM\SOFTWARE\Classes\AppID\{app}"));
        let is_apart = registry::text(&format!(r"{key}\LocalServer32"), "").is_some() || app.is_some_and(|app| registry::text(&app, "LocalService").is_some() || registry::text(&app, "DllSurrogate").is_some());
        is_apart.then(|| registry::text(&key, "").filter(|name| !name.is_empty()).unwrap_or_else(|| class.to_owned()))
    }).clone()
}

// ---- everything about one thing

/// One process did one kind of thing with it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Use {
    /// Its name and number.
    pub process: String,
    pub path: String,
    pub action: Action,
    pub count: usize,
    #[ts(type = "number")]
    pub bytes: u64,
    /// Microseconds since the start.
    #[ts(type = "number")]
    pub first: u64,
    pub step: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub action: Action,
    pub target: String,
    pub count: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Links {
    pub name: String,
    pub uses: Vec<Use>,
    /// Other names: before and after renaming, or the addresses of a host.
    pub also: Vec<String>,
    /// Processes that ran from this file.
    pub ran_as: Vec<String>,
    /// What they did that others can see: where they connected, what they wrote and what they started.
    pub led_to: Vec<Link>,
}

impl Timeline {
    pub fn graph(&self) -> Option<Graph> {
        let mut digest = self.digest.lock().ok()?;
        let names = self.names.read().ok()?;
        digest.update(self, &names);
        Some(digest.graph(&names))
    }

    /// Everything about a file, a key, a host or a process such as "app.exe 77".
    pub fn links(&self, name: &str) -> Option<Links> {
        use Action::*;
        const MOST: usize = 60;
        let names = self.names.read().ok()?;
        let wanted = name.to_lowercase();
        // A host has many ports, and one address can belong to several names.
        let host = wanted.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map(|(host, _)| host.trim_matches(['[', ']']).to_owned());
        let same: HashSet<u32> = names.texts.par_iter().enumerate().filter(|(_, text)| text.len() == name.len() && text.to_lowercase() == wanted).map(|(place, _)| place as u32).collect();
        let answers: HashSet<u32> = names.texts.par_iter().enumerate().filter(|(_, text)| text.split(", ").any(|part| part == host.as_deref().unwrap_or(&wanted))).map(|(place, _)| place as u32).collect();
        let runs: HashSet<u16> = names.about.processes.iter().enumerate().filter(|(_, process)| path::same(&process.path, name) || process.label().to_lowercase() == wanted).map(|(place, _)| place as u16).collect();
        let is_process = names.about.processes.iter().any(|process| process.label().to_lowercase() == wanted);
        const CHUNK: usize = 1 << 16;
        type Part = (HashMap<(u16, u8), Use>, HashSet<u32>, HashMap<(u8, u32), usize>);
        let count = self.len();
        let label = |place: u16| names.about.processes.get(usize::from(place));
        let text = |place: u32| names.texts.get(place as usize).map(Arc::clone).unwrap_or_else(|| "".into());
        let parts: Vec<Part> = (0..count.div_ceil(CHUNK)).into_par_iter().map(|chunk| {
            let mut found: Part = Default::default();
            let from = chunk * CHUNK;
            for (place, bytes) in self.read_rows(from, (from + CHUNK).min(count)).chunks_exact(SIZE).enumerate() {
                let slot = Slot::read(bytes);
                let action = slot.action();
                if same.contains(&slot.target) || same.contains(&slot.note) && matches!(action, RenamedFile | LinkedFile) {
                    let known = found.0.entry((slot.process, action as u8)).or_insert_with(|| Use { process: String::new(), path: String::new(), action, count: 0, bytes: 0, first: slot.time / 10, step: from + place });
                    known.count += 1;
                    known.bytes += if matches!(action.group(), Group::Files | Group::Network) { slot.amount } else { 0 };
                    match action {
                        RenamedFile | LinkedFile => drop(found.1.insert(if same.contains(&slot.target) { slot.note } else { slot.target })),
                        LookedUp => drop(found.1.insert(slot.note)),
                        _ => {}
                    }
                }
                if action == LookedUp && host.is_some() && answers.contains(&slot.note) {
                    found.1.insert(slot.target);
                }
                if runs.contains(&slot.process) && slot.is_ok() && (matches!(action, Connected | LookedUp | OpenedAddress | CreatedFile | RenamedFile | StartedProcess | SetValue | CreatedService | CreatedTask) || action.group() == Group::Injection) {
                    *found.2.entry((action as u8, slot.target)).or_default() += 1;
                }
            }
            found
        }).collect();
        let (mut uses, mut also, mut led) = Part::default();
        for part in parts {
            for (key, new) in part.0 {
                uses.entry(key).and_modify(|known| {
                    known.count += new.count;
                    known.bytes += new.bytes;
                }).or_insert(new);
            }
            also.extend(part.1);
            for (key, count) in part.2 {
                *led.entry(key).or_default() += count;
            }
        }
        let mut uses: Vec<Use> = uses.into_iter().map(|((process, _), found)| Use { process: label(process).map(|process| process.label()).unwrap_or_default(), path: label(process).map(|process| process.path.clone()).unwrap_or_default(), ..found }).collect();
        uses.sort_by_key(|found| (found.first, found.step));
        uses.truncate(MOST);
        let mut led_to: Vec<Link> = led.into_iter().map(|((action, target), count)| Link { action: Action::ALL[usize::from(action)], target: text(target).to_string(), count }).filter(|link| !link.target.is_empty()).collect();
        led_to.sort_by(|a, b| (a.action.group(), a.action, &a.target).cmp(&(b.action.group(), b.action, &b.target)));
        led_to.truncate(MOST);
        let mut also: Vec<String> = also.into_iter().flat_map(|place| text(place).split(", ").map(str::to_owned).collect::<Vec<_>>()).filter(|text| !text.is_empty()).collect();
        also.sort();
        also.dedup();
        also.truncate(MOST);
        let ran_as = if is_process { vec![] } else { runs.iter().filter_map(|place| label(*place)).map(|process| process.label()).collect() };
        Some(Links { name: name.to_owned(), uses, also, ran_as, led_to })
    }
}
