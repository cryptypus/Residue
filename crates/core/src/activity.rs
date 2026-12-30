//! Collects what one app and the programs it starts do while they are watched. Only names and amounts, never contents.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    net::{IpAddr, SocketAddr},
};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    events::{Event, Protocol},
    path,
    steps::{Action, EARLIER, Names, Step},
};

/// Only here so that a program gone wild cannot fill the memory. What does not fit is counted and said.
const MOST: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// The folder the app is installed in, or one that carries its name.
    Own,
    Windows,
    /// Documents, pictures, desktop and the like.
    Personal,
    Temporary,
    /// Folders of other programs.
    Other,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileUse {
    pub path: String,
    pub place: Option<Place>,
    pub read: u64,
    pub written: u64,
    pub is_new: bool,
    pub is_deleted: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct KeyUse {
    pub path: String,
    pub reads: u64,
    /// Names of values that were written or deleted.
    pub changed: Vec<String>,
    pub is_new: bool,
    pub is_deleted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    /// The name that was looked up, if Windows did it. Apps with their own lookup only show an address.
    pub host: Option<String>,
    pub address: String,
    pub port: u16,
    pub protocol: String,
    pub sent: u64,
    pub received: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// Seconds since the start of the watch.
    pub at: u32,
    pub what: Did,
    pub name: String,
    /// "chrome.exe"
    #[serde(default)]
    pub process: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Did {
    CreatedFile,
    WroteFile,
    DeletedFile,
    RenamedFile,
    ChangedValue,
    CreatedKey,
    DeletedKey,
    Contacted,
    StartedProgram,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub seconds: u32,
    pub files: Vec<FileUse>,
    pub keys: Vec<KeyUse>,
    pub contacts: Vec<Contact>,
    pub programs: Vec<String>,
    pub lines: Vec<Line>,
    /// Bytes read and written in files that were open before the watch. Windows does not tell their names.
    pub unnamed: u64,
    /// Events that Windows dropped, and entries beyond the limits.
    pub lost: u64,
}

/// What is needed to say whose a path is.
#[derive(Debug, Clone, Default)]
pub struct Surroundings {
    /// `\Device\HarddiskVolume3` and `C:`
    pub drives: Vec<(String, String)>,
    pub windows: String,
    pub profile: String,
    /// The security id of the person, to recognise their part of the registry.
    pub person: String,
    pub app_folder: String,
    pub app_name: String,
}

impl Surroundings {
    /// `\Device\HarddiskVolume3\x` becomes `C:\x`.
    pub fn disk_path(&self, path: &str) -> String {
        let path = path.strip_prefix(r"\??\").unwrap_or(path);
        for (long, short) in [(r"UNC\", r"\\"), (r"\Device\Mup\", r"\\"), (r"pipe\", r"\\.\pipe\"), (r"\Device\NamedPipe\", r"\\.\pipe\"), (r"\SystemRoot\", &format!("{}\\", self.windows))] {
            if path.get(..long.len()).is_some_and(|start| start.eq_ignore_ascii_case(long)) {
                return format!("{short}{}", &path[long.len()..]);
            }
        }
        for (device, drive) in &self.drives {
            if path::is_within(path, device)
                && let Some(rest) = path.get(device.len()..)
            {
                return format!("{drive}{rest}");
            }
        }
        path.to_owned()
    }

    /// `\REGISTRY\MACHINE\SOFTWARE` becomes `HKLM\SOFTWARE`.
    pub fn key_path(&self, path: &str) -> String {
        let person = &self.person;
        let roots = [
            (r"\REGISTRY\MACHINE".to_owned(), "HKLM".to_owned()),
            (format!(r"\REGISTRY\USER\{person}_Classes"), r"HKCU\Software\Classes".to_owned()),
            (format!(r"\REGISTRY\USER\{person}"), "HKCU".to_owned()),
            (r"\REGISTRY\USER".to_owned(), "HKU".to_owned()),
        ];
        for (long, short) in roots {
            if path::is_within(path, &long)
                && let Some(rest) = path.get(long.len()..)
            {
                return format!("{short}{rest}");
            }
        }
        path.to_owned()
    }
}

/// An installer that is about to be started.
#[derive(Debug, Clone)]
pub struct Expected {
    /// The process that starts it.
    pub parent: u32,
    /// "setup.exe"
    pub name: String,
    /// The Windows Installer, if it runs already. It does the work of every .msi, outside of the installer's own processes.
    pub helpers: Vec<u32>,
}

const WINDOWS_INSTALLER: &str = "msiexec.exe";

pub struct Watch {
    around: Surroundings,
    processes: HashSet<u32>,
    expected: Option<Expected>,
    is_install: bool,
    helpers: HashSet<u32>,
    open: Names,
    files: BTreeMap<String, FileUse>,
    keys: BTreeMap<String, (KeyUse, BTreeSet<String>)>,
    contacts: BTreeMap<(IpAddr, u16, Protocol), (u64, u64)>,
    hosts: HashMap<IpAddr, String>,
    programs: BTreeSet<String>,
    lines: Vec<Line>,
    said: HashSet<(Did, String)>,
    names: HashMap<u32, String>,
    /// Let in by hand. Windows has not told of their start yet.
    announced: HashSet<u32>,
    /// The process whose event is being looked at.
    current: u32,
    unnamed: u64,
    lost: u64,
}

impl Watch {
    pub fn new(around: Surroundings, processes: impl IntoIterator<Item = u32>) -> Self {
        Self {
            around,
            processes: processes.into_iter().collect(),
            expected: None,
            is_install: false,
            helpers: HashSet::new(),
            open: Names::default(),
            files: BTreeMap::new(),
            keys: BTreeMap::new(),
            contacts: BTreeMap::new(),
            hosts: HashMap::new(),
            programs: BTreeSet::new(),
            lines: Vec::new(),
            said: HashSet::new(),
            names: HashMap::new(),
            announced: HashSet::new(),
            current: 0,
            unnamed: 0,
            lost: 0,
        }
    }

    /// Follows an app that is about to be started.
    pub fn expecting(around: Surroundings, expected: Expected) -> Self {
        let mut watch = Self::new(around, []);
        watch.expected = Some(expected);
        watch
    }

    /// Follows an installer from its first moment. It is started after this.
    pub fn for_install(around: Surroundings, expected: Expected) -> Self {
        let mut watch = Self::new(around, []);
        watch.helpers = expected.helpers.iter().copied().collect();
        watch.expected = Some(expected);
        watch.is_install = true;
        watch
    }

    /// Names of processes that run already. Later ones say their names themselves.
    pub fn name_processes(&mut self, names: impl IntoIterator<Item = (u32, String)>) {
        self.names.extend(names);
    }

    /// Lets the caller skip events of other programs before looking into them.
    pub fn follows(&self, process: u32) -> bool {
        self.processes.contains(&process) || self.helpers.contains(&process)
    }

    /// Belongs to the app, and is not only a helper of Windows.
    pub fn is_own(&self, process: u32) -> bool {
        self.processes.contains(&process)
    }

    /// The Windows Installer stays for minutes after its work. It does not count.
    pub fn is_over(&self) -> bool {
        self.processes.is_empty() && self.expected.is_none()
    }

    /// `process` is where the event came from. `at` are seconds since the start.
    pub fn see(&mut self, process: u32, at: u32, event: Event) {
        self.current = process;
        match event {
            Event::Started { process, parent, image } => {
                // Windows uses numbers again. A new program with an old number is not ours unless one of ours started it.
                let name = path::name(&image);
                // Of one that was let in by hand, Windows tells a little later. That is still the same one.
                let is_known = self.announced.remove(&process) && self.processes.contains(&process) && self.names.get(&process).is_some_and(|known| known.eq_ignore_ascii_case(name));
                self.processes.remove(&process);
                self.helpers.remove(&process);
                let is_expected = self.expected.as_ref().is_some_and(|expected| expected.parent == parent && expected.name.eq_ignore_ascii_case(name));
                if is_expected {
                    self.expected = None;
                }
                let is_own = is_known || is_expected || self.processes.contains(&parent);
                if is_own || (self.is_install && (self.helpers.contains(&parent) || name.eq_ignore_ascii_case(WINDOWS_INSTALLER))) {
                    if is_own { &mut self.processes } else { &mut self.helpers }.insert(process);
                    self.names.insert(process, name.to_owned());
                    self.current = parent;
                    let image = self.around.disk_path(&image);
                    self.say(at, Did::StartedProgram, &image);
                    self.programs.insert(image);
                }
            }
            Event::Stopped { process } => {
                self.announced.remove(&process);
                self.processes.remove(&process);
                self.helpers.remove(&process);
            }
            Event::Resolved { name, addresses } => {
                // Everybody's answers help to name an address.
                if self.hosts.len() < MOST {
                    self.hosts.extend(addresses.into_iter().map(|address| (address, name.clone())));
                }
            }
            Event::Traffic { process, .. } if self.follows(process) => {
                if let Some(step) = self.step(event) {
                    self.add(process, at, &step);
                }
            }
            Event::Traffic { .. } | Event::Task { .. } | Event::Asked { .. } => (),
            _ if !self.follows(process) => (),
            event => {
                if let Some(step) = self.step(event) {
                    self.add(process, at, &step);
                }
            }
        }
    }

    /// What an event of Windows means. Has to see all of them, because names are only told once.
    pub fn step(&mut self, event: Event) -> Option<Step> {
        self.open.read(&self.around, event)
    }

    pub fn around(&self) -> &Surroundings {
        &self.around
    }

    /// An app without events of Windows says itself what it starts.
    pub fn follow(&mut self, process: u32, name: &str) {
        self.expected = None;
        self.announced.insert(process);
        self.processes.insert(process);
        self.names.insert(process, name.to_owned());
    }

    /// Counts one step, with names as `step` gives them.
    pub fn add(&mut self, process: u32, at: u32, step: &Step) {
        self.current = process;
        if !step.is_ok {
            return;
        }
        let target = step.target.as_str();
        let is_named = target != EARLIER;
        match step.action {
            Action::CreatedFile => {
                if let Some(file) = self.file(target) {
                    file.is_new = true;
                    file.is_deleted = false;
                    self.say(at, Did::CreatedFile, target);
                }
            }
            Action::ReadFile | Action::WroteFile if !is_named => self.unnamed += step.amount,
            Action::ReadFile => {
                if let Some(file) = self.file(target) {
                    file.read += step.amount;
                }
            }
            Action::WroteFile => {
                if let Some(file) = self.file(target) {
                    file.written += step.amount;
                }
                self.say(at, Did::WroteFile, target);
            }
            Action::DeletedFile if is_named => {
                if let Some(file) = self.file(target) {
                    file.is_deleted = true;
                }
                self.say(at, Did::DeletedFile, target);
            }
            Action::RenamedFile => {
                self.file(target);
                self.say(at, Did::RenamedFile, target);
            }
            Action::CreatedKey => {
                if let Some((key, _)) = self.key(target) {
                    key.is_new = true;
                    self.say(at, Did::CreatedKey, target);
                }
            }
            Action::DeletedKey if is_named => {
                if let Some((key, _)) = self.key(target) {
                    key.is_deleted = true;
                }
                self.say(at, Did::DeletedKey, target);
            }
            Action::ReadValue if is_named => {
                if let Some((key, _)) = self.key(target) {
                    key.reads += 1;
                }
            }
            Action::SetValue | Action::DeletedValue if is_named => {
                self.say(at, Did::ChangedValue, &format!("{target}\\{}", step.note));
                if let Some((_, changed)) = self.key(target) {
                    changed.insert(step.note.clone());
                }
            }
            Action::LookedUp => {
                if self.hosts.len() < MOST {
                    self.hosts.extend(step.note.split(", ").filter_map(|address| Some((address.parse().ok()?, target.to_owned()))));
                }
            }
            Action::StartedProcess => {
                self.say(at, Did::StartedProgram, target);
                self.programs.insert(target.to_owned());
            }
            Action::Connected | Action::Accepted | Action::Sent | Action::Received => {
                if let Some(address) = target.parse::<SocketAddr>().ok().filter(|address| !address.ip().is_unspecified()) {
                    let protocol = if step.note == "UDP" { Protocol::Udp } else { Protocol::Tcp };
                    self.traffic(at, protocol, matches!(step.action, Action::Received | Action::Accepted), step.amount, address.ip(), address.port());
                }
            }
            _ => {}
        }
    }

    fn traffic(&mut self, at: u32, protocol: Protocol, is_incoming: bool, bytes: u64, address: IpAddr, port: u16) {
        if self.contacts.len() >= MOST && !self.contacts.contains_key(&(address, port, protocol)) {
            self.lost += 1;
            return;
        }
        let (sent, received) = self.contacts.entry((address, port, protocol)).or_default();
        *(if is_incoming { received } else { sent }) += bytes;
        let name = self.hosts.get(&address).cloned().unwrap_or_else(|| address.to_string());
        self.say(at, Did::Contacted, &name);
    }

    fn file(&mut self, path: &str) -> Option<&mut FileUse> {
        if self.files.len() >= MOST && !self.files.contains_key(path) {
            self.lost += 1;
            return None;
        }
        let place = self.place(path);
        Some(self.files.entry(path.to_owned()).or_insert_with(|| FileUse { path: path.to_owned(), place: Some(place), ..FileUse::default() }))
    }

    fn key(&mut self, path: &str) -> Option<&mut (KeyUse, BTreeSet<String>)> {
        if self.keys.len() >= MOST && !self.keys.contains_key(path) {
            self.lost += 1;
            return None;
        }
        Some(self.keys.entry(path.to_owned()).or_insert_with(|| (KeyUse { path: path.to_owned(), ..KeyUse::default() }, BTreeSet::new())))
    }

    /// The same thing is said once. A program can write to one file a thousand times a second.
    fn say(&mut self, at: u32, what: Did, name: &str) {
        if self.said.len() >= MOST {
            self.lost += 1;
        } else if self.said.insert((what, name.to_owned())) {
            let process = self.names.get(&self.current).cloned().unwrap_or_default();
            self.lines.push(Line { at, what, name: name.to_owned(), process });
        }
    }

    fn place(&self, path: &str) -> Place {
        let around = &self.around;
        let below = |folder: &str| !folder.is_empty() && path::is_within(path, folder);
        let profile = |name: &str| below(&format!("{}\\{name}", around.profile));
        if path.to_lowercase().contains(r"\appdata\local\temp\") || below(&format!("{}\\Temp", around.windows)) {
            Place::Temporary
        } else if below(&around.app_folder) || (around.app_name.len() >= 3 && path.split('\\').rev().skip(1).any(|part| part.to_lowercase().contains(&around.app_name.to_lowercase()))) {
            Place::Own
        } else if below(&around.windows) {
            Place::Windows
        } else if ["Documents", "Desktop", "Pictures", "Downloads", "Music", "Videos", "OneDrive"].into_iter().any(profile) {
            Place::Personal
        } else {
            Place::Other
        }
    }

    /// A copy for the window. The busiest come first.
    pub fn so_far(&self, seconds: u32, dropped: u64) -> Activity {
        let mut files: Vec<FileUse> = self.files.values().cloned().collect();
        files.sort_by_key(|file| std::cmp::Reverse((file.written > 0 || file.is_new || file.is_deleted, file.written, file.read)));
        let mut keys: Vec<KeyUse> = self.keys.values().map(|(key, changed)| KeyUse { changed: changed.iter().cloned().collect(), ..key.clone() }).collect();
        keys.sort_by_key(|key| std::cmp::Reverse((key.is_new || key.is_deleted || !key.changed.is_empty(), key.reads)));
        let mut contacts: Vec<Contact> = self.contacts.iter().map(|((address, port, protocol), (sent, received))| Contact {
            host: self.hosts.get(address).cloned(),
            address: address.to_string(),
            port: *port,
            protocol: if *protocol == Protocol::Tcp { "TCP" } else { "UDP" }.to_owned(),
            sent: *sent,
            received: *received,
        }).collect();
        contacts.sort_by_key(|contact| std::cmp::Reverse(contact.sent + contact.received));
        Activity { seconds, files, keys, contacts, programs: self.programs.iter().cloned().collect(), lines: self.lines.iter().rev().cloned().collect(), unnamed: self.unnamed, lost: self.lost + dropped }
    }
}
