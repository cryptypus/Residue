//! What an app did, one thing after the other. Calls from the probe and events of Windows both become steps.

use std::{collections::HashMap, net::{IpAddr, SocketAddr}};

use residue_wire::{Kind, LOADED, SPECS};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    activity::Surroundings,
    events::{Change, Event, Protocol},
    half,
    mask,
    record::Call,
};

macro_rules! actions {
    ($($group:ident: $($action:ident)*;)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
        #[ts(export)]
        #[serde(rename_all = "camelCase")]
        #[repr(u8)]
        pub enum Group { $($group),* }

        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
        #[ts(export)]
        #[serde(rename_all = "camelCase")]
        #[repr(u8)]
        pub enum Action { $($($action),*),* }

        impl Group {
            pub const ALL: &[Self] = &[$(Self::$group),*];
        }

        impl Action {
            /// In the order of their numbers, which are kept on disk.
            pub const ALL: &[Self] = &[$($(Self::$action),*),*];

            pub fn group(self) -> Group {
                match self { $($(Self::$action)|* => Group::$group),* }
            }
        }
    };
}

actions! {
    Files: OpenedFile CreatedFile ReadFile WroteFile DeletedFile RenamedFile LinkedFile CreatedPipe;
    Registry: OpenedKey CreatedKey ReadValue SetValue DeletedValue DeletedKey RenamedKey;
    Network: LookedUp Connected Accepted Listened Sent Received OpenedAddress;
    Processes: StartedProcess PreparedProcess OpenedProcess StoppedProcess Ended;
    Threads: StartedThread OpenedThread PausedThread QueuedCall ChangedThread;
    Memory: MadeRunnable HeldCode HeldProgram ChangedCode;
    Modules: Loaded LoadedDriver;
    Services: CreatedService OpenedService StartedService ControlledService ChangedService DeletedService;
    Tasks: UsedTasks CreatedTask ChangedTask DeletedTask;
    Com: UsedObject;
    Wmi: UsedWmi AskedWmi;
    Clipboard: OpenedClipboard ReadClipboard WroteClipboard EmptiedClipboard;
    Screen: ReadScreen ReadWindow;
    Input: WatchedInput SentInput;
    Crypto: ChoseAlgorithm Encrypted Decrypted Signed ProtectedData UnprotectedData;
    Injection: WroteMemory ReadMemory ChangedMemory StartedThreadThere QueuedCallThere;
    Locks: CreatedLock;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
#[repr(u8)]
pub enum Origin {
    /// The probe in the app.
    App,
    /// The event system of Windows.
    Windows,
    /// Found by comparing before and after.
    Snapshot,
}

impl Origin {
    pub const ALL: &[Self] = &[Self::App, Self::Windows, Self::Snapshot];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub action: Action,
    /// A path, a key, a host. Paths are still as Windows names them.
    pub target: String,
    /// What does not fit there: a value, a command line, an older name.
    pub note: String,
    /// Bytes, where that makes sense.
    pub amount: u64,
    pub is_ok: bool,
}

impl Step {
    pub fn new(action: Action, target: impl Into<String>) -> Self {
        Self { action, target: target.into(), note: String::new(), amount: 0, is_ok: true }
    }
    fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    fn amount(mut self, amount: u64) -> Self {
        self.amount = amount;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Thing {
    File(String),
    Key(String),
    Process(u32),
    /// A thread of this process, or 0 if that is not known.
    Thread(u32),
    Socket(String),
}

/// Remembers what the handles of one process stand for.
#[derive(Debug, Default)]
pub struct Reader {
    process: u32,
    things: HashMap<u64, Thing>,
    services: HashMap<u64, String>,
    hosts: HashMap<u64, String>,
    /// Pointers are half as wide.
    is_32: bool,
    /// Where Windows' own code lies that starts processes.
    starter: Option<(u64, u64)>,
    find_starter: Option<fn(&str) -> Option<(u32, u32)>>,
    /// The folder it started in.
    folder: Option<String>,
}

const THIS_PROCESS: u64 = u64::MAX;
const THIS_THREAD: u64 = u64::MAX - 1;
/// Stands for the name of something that was open before anybody watched.
pub const EARLIER: &str = "(opened earlier)";

/// Classes that stand for a whole part of Windows.
const TASK_CLASSES: [&str; 2] = ["{0f87369f-a4e5-4cfc-bd3e-73e6154572dd}", "{148bd52a-a2ab-11ce-b11f-00aa00530503}"];
const WMI_CLASSES: [&str; 4] = ["{4590f811-1d3a-11d0-891f-00aa004b2e24}", "{cb8555cc-9128-11d1-ad9b-00c04fd8fdff}", "{674b6698-ee92-11d0-ad71-00c04fd8fdff}", "{172bddf8-ceea-11d1-8b05-00600806d9b6}"];

impl Reader {
    pub fn new(process: u32, is_32: bool) -> Self {
        Self { process, is_32, ..Self::default() }
    }

    /// `find` gives the part of kernelbase.dll that starts processes.
    /// Where a program works that was started just now. It holds this folder open before anybody can watch it.
    pub fn set_folder(&mut self, folder: &str) {
        self.folder = Some(format!(r"\??\{}", folder.trim_end_matches('\\')));
    }

    pub fn with_starter(self, find: fn(&str) -> Option<(u32, u32)>) -> Self {
        Self { find_starter: Some(find), ..self }
    }

    fn name_of_file(&self, handle: u64) -> String {
        match self.things.get(&handle) {
            Some(Thing::File(path)) => path.clone(),
            _ => EARLIER.to_owned(),
        }
    }

    fn name_of_key(&self, handle: u64) -> Option<String> {
        const ROOTS: [(u64, &str); 5] = [(0x8000_0000, "HKCR"), (0x8000_0001, "HKCU"), (0x8000_0002, "HKLM"), (0x8000_0003, "HKU"), (0x8000_0005, "HKCC")];
        match self.things.get(&handle) {
            Some(Thing::Key(path)) => Some(path.clone()),
            _ => ROOTS.iter().find(|(root, _)| *root == handle & 0xffff_ffff).map(|(_, name)| (*name).to_owned()),
        }
    }

    fn below(&self, root: u64, name: String, is_key: bool) -> String {
        if root == 0 {
            return name;
        }
        let root = if is_key { self.name_of_key(root).unwrap_or_else(|| EARLIER.to_owned()) } else if let Some(folder) = self.folder.as_ref().filter(|_| !self.things.contains_key(&root)) { folder.clone() } else { self.name_of_file(root) };
        if name.is_empty() { root } else { format!("{}\\{name}", root.trim_end_matches('\\')) }
    }

    fn process_of(&self, handle: u64) -> u32 {
        match self.things.get(&handle) {
            _ if handle == THIS_PROCESS => self.process,
            Some(Thing::Process(id)) => *id,
            _ => 0,
        }
    }

    /// Goes through one call and tells what happened.
    pub fn read(&mut self, call: &Call, mut step: impl FnMut(Step)) {
        use Action::*;
        let name = |arg: u8| call.names.iter().find(|name| name.arg == arg);
        let wide = |arg: u8| name(arg).map(|name| name.wide()).unwrap_or_default();
        let ansi = |arg: u8| name(arg).map(|name| name.ansi()).unwrap_or_default();
        if call.spec == LOADED {
            let file = wide(2);
            if file.to_lowercase().ends_with(r"\kernelbase.dll") {
                self.starter = self.find_starter.and_then(|find| find(&file)).map(|(from, to)| (call.args[0] + u64::from(from), call.args[0] + u64::from(to)));
            }
            return step(Step::new(Loaded, file).amount(call.args[1]));
        }
        let Some(spec) = SPECS.get(usize::from(call.spec)) else { return };
        let args = &call.args;
        // Calls into the kernel say how it went with their number. Everything else has its own way.
        let is_done = call.end == 0 || (call.result as u32 as i32) >= 0;
        let own = self.process;
        let is_true = call.result as u32 != 0;
        let mut say = |made: Step, is_ok: bool| step(Step { is_ok, ..made });
        match spec.name {
            "NtCreateFile" | "NtOpenFile" => {
                let path = self.below(args[2], wide(2), false);
                // For opened files the amount says how it went. 2 means that it was not there before.
                let is_new = is_done && args[3] == 2;
                if is_done {
                    self.things.insert(args[0], Thing::File(path.clone()));
                }
                // Sockets are opened as files too. What is done with them is told on its own.
                if !path.starts_with(r"\Device\Afd") {
                    // It goes away with the handle. The command processor deletes like this.
                    const DELETE_ON_CLOSE: u64 = 0x1000;
                    let options = args[if spec.name == "NtOpenFile" { 5 } else { 8 }];
                    let is_gone = is_done && options & DELETE_ON_CLOSE != 0;
                    let gone = is_gone.then(|| Step::new(DeletedFile, path.clone()));
                    say(Step::new(if is_new { CreatedFile } else { OpenedFile }, path), is_done);
                    if let Some(gone) = gone {
                        say(gone, true);
                    }
                }
            }
            "NtReadFile" | "NtWriteFile" => {
                let bytes = if args[4] == 0 && call.result == PENDING { args[6] } else { args[4] };
                let is_write = spec.name == "NtWriteFile";
                say(Step::new(if is_write { WroteFile } else { ReadFile }, self.name_of_file(args[0])).amount(bytes), is_done || call.result as u32 == END_OF_FILE);
            }
            "NtDeleteFile" => {
                let path = self.below(args[0], wide(0), false);
                say(Step::new(DeletedFile, path), is_done);
            }
            "NtSetInformationFile" => {
                let path = self.name_of_file(args[0]);
                match args[4] {
                    // Asking for deletion can also be taken back.
                    13 | 64 if args[2] & 1 == 1 => {
                        say(Step::new(DeletedFile, path), is_done);
                    }
                    10 | 65 | 11 | 72 => {
                        let new = wide(2);
                        let new = if args[2] == 0 && !new.starts_with('\\') { format!("{}\\{new}", path.rsplit_once('\\').map_or("", |(folder, _)| folder)) } else { self.below(args[2], new, false) };
                        let is_move = matches!(args[4], 10 | 65);
                        if is_done && is_move {
                            self.things.insert(args[0], Thing::File(new.clone()));
                        }
                        say(Step::new(if is_move { RenamedFile } else { LinkedFile }, new).note(path), is_done);
                    }
                    _ => {}
                }
            }
            "NtClose" => {
                self.things.remove(&args[0]);
            }
            "NtDuplicateObject" => {
                if is_done && args[0] == THIS_PROCESS && args[2] == THIS_PROCESS {
                    let thing = match args[1] {
                        THIS_PROCESS => Some(Thing::Process(own)),
                        THIS_THREAD => Some(Thing::Thread(own)),
                        handle => self.things.get(&handle).cloned(),
                    };
                    thing.map(|thing| self.things.insert(args[3], thing));
                }
            }
            "NtDeviceIoControlFile" => self.socket(call, &mut say),
            "NtCreateKey" | "NtOpenKey" | "NtOpenKeyEx" => {
                const ALL_KEYS: u64 = 0x100;
                let mut path = self.below(args[2], wide(2), true);
                if self.is_32 && args[1] & ALL_KEYS == 0 {
                    path = half::key(&path).unwrap_or(path);
                }
                let is_new = is_done && spec.name == "NtCreateKey" && args[6] == 1;
                if is_done {
                    self.things.insert(args[0], Thing::Key(path.clone()));
                }
                say(Step::new(if is_new { CreatedKey } else { OpenedKey }, path), is_done);
            }
            "NtSetValueKey" | "NtQueryValueKey" | "NtDeleteValueKey" => {
                let key = self.name_of_key(args[0]);
                let value = wide(1);
                let (action, amount) = match spec.name {
                    "NtSetValueKey" => (SetValue, args[5]),
                    "NtDeleteValueKey" => (DeletedValue, 0),
                    _ => (ReadValue, 0),
                };
                say(Step::new(action, key.unwrap_or_else(|| EARLIER.to_owned())).note(if value.is_empty() { DEFAULT.to_owned() } else { value }).amount(amount), is_done || matches!(call.result as u32, BUFFER_OVERFLOW | BUFFER_TOO_SMALL));
            }
            "NtDeleteKey" | "NtRenameKey" => {
                let key = self.name_of_key(args[0]);
                let is_delete = spec.name == "NtDeleteKey";
                let key = key.unwrap_or_else(|| EARLIER.to_owned());
                say(if is_delete { Step::new(DeletedKey, key) } else { Step::new(RenamedKey, key).note(wide(1)) }, is_done);
            }
            "NtCreateUserProcess" => {
                let mut words = call.names.iter().filter(|name| name.arg == 8).map(|name| name.wide());
                let (program, line) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
                let child = args[0] as u32;
                if is_done {
                    self.things.insert(args[0] >> 32, Thing::Process(child));
                    self.things.insert(args[1], Thing::Thread(child));
                }
                say(Step::new(StartedProcess, program).note(mask::line(&line)).amount(u64::from(child)), is_done);
            }
            "NtOpenProcess" => {
                let other = args[3] as u32;
                if is_done {
                    self.things.insert(args[0], Thing::Process(other));
                }
                if other != own {
                    say(Step::new(OpenedProcess, process_name(other)).note(format!("{:#x}", args[1])).amount(u64::from(other)), is_done);
                }
            }
            "NtTerminateProcess" => {
                let other = self.process_of(args[0]);
                // Without a process it only ends its own other threads.
                if args[0] != 0 {
                    say(if other == own { Step::new(Ended, "") } else { Step::new(StoppedProcess, process_name(other)) }.note(format!("{:#x}", args[1] as u32)), true);
                }
            }
            "NtCreateThreadEx" => {
                let other = self.process_of(args[3]);
                if is_done {
                    self.things.insert(args[0], Thing::Thread(other));
                }
                let start = format!("{:#x}", args[4]);
                say(if other == own { Step::new(StartedThread, start) } else { Step::new(StartedThreadThere, process_name(other)).note(start) }, is_done);
            }
            "NtOpenThread" => {
                if is_done {
                    self.things.insert(args[0], Thing::Thread(0));
                }
                say(Step::new(OpenedThread, "").note(format!("{:#x}", args[1])), is_done);
            }
            "NtSuspendThread" | "NtSetContextThread" | "NtQueueApcThread" | "NtQueueApcThreadEx" => {
                let other = match self.things.get(&args[0]) {
                    _ if args[0] == THIS_THREAD => own,
                    Some(Thing::Thread(process)) => *process,
                    _ => 0,
                };
                let is_other = other != own && other != 0;
                let action = match spec.name {
                    "NtSuspendThread" => PausedThread,
                    "NtSetContextThread" => ChangedThread,
                    _ if is_other => QueuedCallThere,
                    _ => QueuedCall,
                };
                say(Step::new(action, if is_other { process_name(other) } else { String::new() }), is_done);
            }
            "NtAllocateVirtualMemory" | "NtProtectVirtualMemory" => {
                let other = self.process_of(args[0]);
                let is_new = spec.name == "NtAllocateVirtualMemory";
                let (size, protection) = if is_new { (args[3], args[5]) } else { (args[2], args[3]) };
                let is_runnable = protection & 0xf0 != 0;
                let made = if other != own { Step::new(ChangedMemory, process_name(other)) } else if is_runnable { Step::new(MadeRunnable, format!("{:#x}", args[1])) } else { return };
                say(made.note(protection_name(protection)).amount(size), is_done);
            }
            "NtMapViewOfSection" | "NtUnmapViewOfSection" => {
                let handle = args[usize::from(spec.name == "NtMapViewOfSection")];
                let other = self.process_of(handle);
                if other != own {
                    say(Step::new(ChangedMemory, process_name(other)).note(if spec.name == "NtMapViewOfSection" { protection_name(args[9]) } else { String::new() }), is_done);
                }
            }
            "NtWriteVirtualMemory" | "NtReadVirtualMemory" => {
                let other = self.process_of(args[0]);
                if other != own {
                    // Windows itself writes into every new process, right from CreateProcess.
                    let is_start = self.starter.zip(call.frames.first()).is_some_and(|((from, to), frame)| (from..to).contains(frame));
                    say(Step::new(if is_start { PreparedProcess } else if spec.name == "NtWriteVirtualMemory" { WroteMemory } else { ReadMemory }, process_name(other)).note(format!("{:#x}", args[1])).amount(args[3]), is_done);
                }
            }
            "NtLoadDriver" => say(Step::new(LoadedDriver, wide(0)), is_done),
            "NtCreateNamedPipeFile" => {
                let path = self.below(args[2], wide(2), false);
                if is_done {
                    self.things.insert(args[0], Thing::File(path.clone()));
                }
                say(Step::new(CreatedPipe, path), is_done);
            }
            "NtCreateMutant" => {
                let name = wide(2);
                if !name.is_empty() {
                    say(Step::new(CreatedLock, name), is_done);
                }
            }
            "NtUserOpenClipboard" => say(Step::new(OpenedClipboard, ""), is_true),
            "NtUserEmptyClipboard" => say(Step::new(EmptiedClipboard, ""), is_true),
            "NtUserGetClipboardData" => say(Step::new(ReadClipboard, format_name(args[0])), is_true),
            "NtUserSetClipboardData" => say(Step::new(WroteClipboard, format_name(args[0])), is_true),
            "NtUserSetWindowsHookEx" => say(Step::new(WatchedInput, hook_name(args[3] as i32)).note(if args[2] == 0 { "everywhere" } else { "one thread" }), call.result != 0),
            "NtUserRegisterRawInputDevices" => say(Step::new(WatchedInput, "raw input"), is_true),
            "NtUserSendInput" => say(Step::new(SentInput, "").amount(args[0]), is_true),
            "NtUserPrintWindow" => say(Step::new(ReadWindow, ""), is_true),
            "NtGdiBitBlt" | "NtGdiStretchBlt" => say(Step::new(ReadScreen, format!("{} × {}", args[3] as u32, args[4] as u32)), is_true),
            "CreateServiceW" | "CreateServiceA" => {
                let read = |arg| if spec.name == "CreateServiceW" { wide(arg) } else { ansi(arg) };
                let name = read(1);
                self.services.insert(call.result, name.clone());
                say(Step::new(CreatedService, name).note(mask::line(&read(7))), call.result != 0);
            }
            "OpenServiceW" => {
                self.services.insert(call.result, wide(1));
                say(Step::new(OpenedService, wide(1)), call.result != 0);
            }
            "StartServiceW" | "ControlService" | "DeleteService" | "ChangeServiceConfigW" => {
                let service = self.services.get(&args[0]).cloned().unwrap_or_default();
                let (action, note) = match spec.name {
                    "StartServiceW" => (StartedService, String::new()),
                    "ControlService" => (ControlledService, control_name(args[1]).to_owned()),
                    "DeleteService" => (DeletedService, String::new()),
                    _ => (ChangedService, mask::line(&wide(4))),
                };
                say(Step::new(action, service).note(note), is_true);
            }
            "CoCreateInstance" | "CoCreateInstanceEx" | "CoGetClassObject" => {
                let class = name(0).and_then(|name| name.guid()).unwrap_or_default();
                let action = if TASK_CLASSES.contains(&class.as_str()) { UsedTasks } else if WMI_CLASSES.contains(&class.as_str()) { UsedWmi } else { UsedObject };
                say(Step::new(action, class), is_done);
            }
            "BCryptOpenAlgorithmProvider" => say(Step::new(ChoseAlgorithm, wide(1)), is_done),
            "BCryptEncrypt" | "NCryptEncrypt" => say(Step::new(Encrypted, "").amount(args[2]), is_done),
            "BCryptDecrypt" | "NCryptDecrypt" => say(Step::new(Decrypted, "").amount(args[2]), is_done),
            "CryptEncrypt" => say(Step::new(Encrypted, "").amount(args[5]), is_true),
            "CryptDecrypt" => say(Step::new(Decrypted, "").amount(args[5]), is_true),
            "NCryptSignHash" => say(Step::new(Signed, ""), is_done),
            "CryptProtectData" => say(Step::new(ProtectedData, ""), is_true),
            "CryptUnprotectData" => say(Step::new(UnprotectedData, ""), is_true),
            "GetAddrInfoW" | "GetAddrInfoExW" | "DnsQuery_W" | "getaddrinfo" | "gethostbyname" => {
                let host = if matches!(spec.name, "getaddrinfo" | "gethostbyname") { ansi(0) } else { wide(0) };
                if !host.is_empty() {
                    let found = call.names.iter().filter(|name| name.arg == 3).filter_map(|name| Some(socket_address(name.bytes)?.0));
                    say(Step::new(LookedUp, host.to_lowercase()).note(list(found)), if spec.name == "gethostbyname" { call.result != 0 } else { call.result as u32 == 0 || call.result as u32 == IO_PENDING });
                }
            }
            "WinHttpConnect" | "InternetConnectW" | "InternetConnectA" => {
                let host = if spec.name == "InternetConnectA" { ansi(1) } else { wide(1) };
                self.hosts.insert(call.result, format!("{host}:{}", args[2] as u16));
            }
            "WinHttpOpenRequest" | "HttpOpenRequestW" | "HttpOpenRequestA" => {
                let read = |arg| if spec.name == "HttpOpenRequestA" { ansi(arg) } else { wide(arg) };
                let path = read(2);
                let host = self.hosts.get(&args[0]).cloned().unwrap_or_default();
                let verb = Some(read(1)).filter(|verb| !verb.is_empty()).unwrap_or_else(|| "GET".to_owned());
                say(Step::new(OpenedAddress, mask::address(&format!("{host}{}{path}", if path.starts_with('/') { "" } else { "/" }))).note(verb), call.result != 0);
            }
            "InternetOpenUrlW" => say(Step::new(OpenedAddress, mask::address(&wide(1))), call.result != 0),
            "InternetOpenUrlA" => say(Step::new(OpenedAddress, mask::address(&ansi(1))), call.result != 0),
            _ => {}
        }
    }

    fn socket(&mut self, call: &Call, say: &mut impl FnMut(Step, bool)) {
        const BIND: u64 = 0x12003;
        const SENDS: [u64; 2] = [0x1201f, 0x12023];
        let (code, handle) = (call.args[5], call.args[0]);
        // It goes on in the background, and that is normal.
        let is_ok = call.result as u32 as i32 >= 0;
        if matches!(code, BIND | 0x12007 | 0x120c7) {
            let bytes = call.names.first().map(|name| name.bytes).unwrap_or_default();
            let at = if code == BIND { 4 } else if self.is_32 { 12 } else { 24 };
            let Some((address, port)) = bytes.get(at..).and_then(socket_address) else { return };
            let name = SocketAddr::new(address, port).to_string();
            if code == BIND {
                // Port 0 lets Windows choose. Every connection begins with that.
                if port != 0 {
                    say(Step::new(Action::Listened, name), is_ok);
                }
                return;
            }
            self.things.insert(handle, Thing::Socket(name.clone()));
            say(Step::new(Action::Connected, name), is_ok);
            return;
        }
        let name = match self.things.get(&handle) {
            Some(Thing::Socket(name)) => name.clone(),
            _ => String::new(),
        };
        let is_send = SENDS.contains(&code);
        let amount = if is_send { call.args[8] } else { call.args[4] };
        if is_send || amount > 0 {
            say(Step::new(if is_send { Action::Sent } else { Action::Received }, name).amount(amount), is_ok);
        }
    }
}

/// The value of a key that has no name.
pub const DEFAULT: &str = "(Default)";
const PENDING: u64 = 0x103;
const IO_PENDING: u32 = 997;
const END_OF_FILE: u32 = 0xc000_0011;
const BUFFER_OVERFLOW: u32 = 0x8000_0005;
const BUFFER_TOO_SMALL: u32 = 0xc000_0023;

/// The number stands in until somebody knows the name.
pub fn process_name(id: u32) -> String {
    if id == 0 { String::new() } else { format!("#{id}") }
}

fn socket_address(bytes: &[u8]) -> Option<(IpAddr, u16)> {
    let family = u16::from_le_bytes(*bytes.first_chunk()?);
    let port = u16::from_be_bytes(*bytes.get(2..)?.first_chunk()?);
    let address = match family {
        2 => IpAddr::from(*bytes.get(4..)?.first_chunk::<4>()?),
        23 => IpAddr::from(*bytes.get(8..)?.first_chunk::<16>()?).to_canonical(),
        _ => return None,
    };
    Some((address, port))
}

/// Addresses, each once.
fn list(addresses: impl IntoIterator<Item = IpAddr>) -> String {
    let mut found: Vec<String> = Vec::new();
    for address in addresses.into_iter().map(|address| address.to_string()) {
        if !found.contains(&address) {
            found.push(address);
        }
    }
    found.join(", ")
}

fn protection_name(protection: u64) -> String {
    match protection & 0xff {
        0x01 => "none",
        0x02 => "read",
        0x04 | 0x08 => "read, write",
        0x10 => "run",
        0x20 => "read, run",
        0x40 | 0x80 => "read, write, run",
        _ => "",
    }
    .to_owned()
}

fn format_name(format: u64) -> String {
    match format {
        1 | 7 | 13 => "text".to_owned(),
        2 | 8 | 17 => "picture".to_owned(),
        15 => "files".to_owned(),
        other => format!("format {other}"),
    }
}

fn hook_name(hook: i32) -> String {
    match hook {
        2 | 13 => "keyboard".to_owned(),
        7 | 14 => "mouse".to_owned(),
        other => format!("hook {other}"),
    }
}

fn control_name(control: u64) -> &'static str {
    match control {
        1 => "stop",
        2 => "pause",
        3 => "continue",
        _ => "",
    }
}

/// Remembers the names of what is open, for events of Windows.
#[derive(Debug, Default)]
pub struct Names {
    files: HashMap<u64, String>,
    keys: HashMap<u64, String>,
}

impl Names {
    fn key(&self, around: &Surroundings, object: u64, key: &str) -> Option<String> {
        if key.starts_with('\\') { Some(around.key_path(key)) } else { self.keys.get(&object).cloned() }
    }

    fn value(&self, around: &Surroundings, action: Action, object: u64, key: &str, value: String) -> Option<Step> {
        Some(Step::new(action, self.key(around, object, key)?).note(if value.is_empty() { DEFAULT.to_owned() } else { value }))
    }

    /// An event of Windows as a step, with the usual names. None if it says nothing by itself.
    pub fn read(&mut self, around: &Surroundings, event: Event) -> Option<Step> {
        use Action::*;
        let moved = |action, object, bytes: u32| Some(Step::new(action, self.files.get(&object).map_or(EARLIER, |path| path)).amount(u64::from(bytes)));
        match event {
            Event::FileRead { object, bytes } => moved(ReadFile, object, bytes),
            Event::FileWritten { object, bytes } => moved(WroteFile, object, bytes),
            Event::FileOpened { object, path, is_new } => {
                let path = around.disk_path(&path);
                self.files.insert(object, path.clone());
                Some(Step::new(if is_new { CreatedFile } else { OpenedFile }, path))
            }
            Event::FileDeleted { path } => Some(Step::new(DeletedFile, around.disk_path(&path))),
            Event::FileRenamed { object, path } => {
                let path = around.disk_path(&path);
                let before = self.files.insert(object, path.clone()).unwrap_or_default();
                Some(Step::new(RenamedFile, path).note(before))
            }
            Event::KeyOpened { base_object, object, base, name, is_new } => {
                let base = if base.is_empty() { self.keys.get(&base_object).cloned().unwrap_or_default() } else { around.key_path(&base) };
                let path = if name.starts_with('\\') { around.key_path(&name) } else { [base.as_str(), name.as_str()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\\") };
                if path.is_empty() {
                    return None;
                }
                self.keys.insert(object, path.clone());
                Some(Step::new(if is_new { CreatedKey } else { OpenedKey }, path))
            }
            Event::KeyClosed { object } => {
                self.keys.remove(&object);
                None
            }
            Event::KeyDeleted { object, key } => Some(Step::new(DeletedKey, self.key(around, object, &key)?)),
            Event::ValueRead { object, key, value } => self.value(around, ReadValue, object, &key, value),
            Event::ValueSet { object, key, value } => self.value(around, SetValue, object, &key, value),
            Event::ValueDeleted { object, key, value } => self.value(around, DeletedValue, object, &key, value),
            Event::Traffic { protocol, is_incoming, is_new, bytes, address, port, .. } => {
                let action = match (is_new, is_incoming) {
                    (true, false) => Connected,
                    (true, true) => Accepted,
                    (false, false) => Sent,
                    (false, true) => Received,
                };
                Some(Step::new(action, SocketAddr::new(address, port).to_string()).note(if protocol == Protocol::Udp { "UDP" } else { "" }).amount(u64::from(bytes)))
            }
            Event::Resolved { name, addresses } => Some(Step::new(LookedUp, name).note(list(addresses))),
            Event::Task { name, change } => Some(Step::new(match change { Change::Created => CreatedTask, Change::Changed => ChangedTask, Change::Deleted => DeletedTask }, name)),
            Event::Asked { question, .. } => Some(Step::new(AskedWmi, mask::line(&question))),
            Event::Started { .. } | Event::Stopped { .. } => None,
        }
    }
}

/// Paths of the probe are the ones Windows uses inside. Here they get their usual names.
pub fn rename(step: &mut Step, around: &Surroundings, is_32: bool) {
    match step.action.group() {
        Group::Files => {
            step.target = around.disk_path(&step.target);
            step.note = around.disk_path(&step.note);
        }
        Group::Modules => step.target = around.disk_path(&step.target),
        Group::Processes if step.action == Action::StartedProcess => step.target = around.disk_path(&step.target),
        Group::Registry => step.target = around.key_path(&step.target),
        _ => {}
    }
    if is_32 && matches!(step.action.group(), Group::Files | Group::Modules | Group::Processes) {
        if let Some(real) = half::file(&step.target, &around.windows) {
            step.target = real;
        }
        // Elsewhere it is a command line, and that stays as it was.
        if step.action.group() == Group::Files && let Some(real) = half::file(&step.note, &around.windows) {
            step.note = real;
        }
    }
}

/// An argument for people: a name if there is one, and otherwise its number the usual way.
pub fn argument(kind: Kind, value: u64) -> Option<String> {
    Some(match kind {
        Kind::Skip => return None,
        Kind::Number | Kind::Long | Kind::Number32 | Kind::Size | Kind::Status => value.to_string(),
        Kind::Handle if value == THIS_PROCESS => "this process".to_owned(),
        Kind::Handle if value == THIS_THREAD => "this thread".to_owned(),
        Kind::NewProcess => (value as u32).to_string(),
        Kind::Hex | Kind::Address | Kind::Handle | Kind::NewHandle => format!("{value:#x}"),
        Kind::Object | Kind::FileChange | Kind::Socket if value != 0 => format!("{value:#x}"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use residue_wire::MOST_ARGS;

    use super::*;
    use crate::record::Name;

    fn call<'a>(name: &str, args: &[u64], names: Vec<Name<'a>>) -> Call<'a> {
        let spec = SPECS.iter().position(|spec| spec.name == name).unwrap() as u16;
        let mut all = [0; MOST_ARGS];
        all[..args.len()].copy_from_slice(args);
        Call { spec, thread: 1, start: 1, end: 2, result: 0, args: all, count: args.len(), frames: vec![], names }
    }

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    fn read(reader: &mut Reader, call: &Call) -> Vec<Step> {
        let mut steps = vec![];
        reader.read(call, |step| steps.push(step));
        steps
    }

    #[test]
    fn follows_handles_until_they_are_closed() {
        let mut reader = Reader::new(10, false);
        let path = wide(r"\??\C:\a.txt");
        let opened = call("NtCreateFile", &[0x40, 0, 0, 2], vec![Name { arg: 2, is_cut: false, bytes: &path }]);
        let steps = read(&mut reader, &opened);
        assert_eq!((steps[0].action, steps[0].target.as_str()), (Action::CreatedFile, r"\??\C:\a.txt"));
        let write = call("NtWriteFile", &[0x40, 0, 0, 0, 5000, 0, 5000], vec![]);
        assert_eq!(read(&mut reader, &write)[0], Step::new(Action::WroteFile, r"\??\C:\a.txt").amount(5000));
        read(&mut reader, &call("NtClose", &[0x40], vec![]));
        assert_eq!(read(&mut reader, &write)[0].target, EARLIER, "the number may already stand for something else");
        let mut failed = opened.clone();
        failed.result = 0xffff_ffff_c000_0034;
        let steps = read(&mut reader, &failed);
        assert!(!steps[0].is_ok);
    }

    #[test]
    fn a_file_that_goes_with_its_handle_is_deleted() {
        let mut reader = Reader::new(10, false);
        reader.set_folder(r"C:\work\");
        let name = wide("a.txt");
        let path = || vec![Name { arg: 2, is_cut: false, bytes: &name }];
        let steps = read(&mut reader, &call("NtOpenFile", &[0x40, 0x10000, 0x99, 1, 7, 0x1040], path()));
        assert_eq!(steps.iter().map(|step| (step.action, step.target.as_str())).collect::<Vec<_>>(), [(Action::OpenedFile, r"\??\C:\work\a.txt"), (Action::DeletedFile, r"\??\C:\work\a.txt")]);
        assert_eq!(read(&mut reader, &call("NtOpenFile", &[0x44, 0x10000, 0x99, 1, 7, 0x40], path())).len(), 1);
    }

    #[test]
    fn tells_other_processes_from_its_own() {
        let mut reader = Reader::new(10, false);
        let own = call("NtProtectVirtualMemory", &[THIS_PROCESS, 0x1000, 4096, 0x20], vec![]);
        assert_eq!(read(&mut reader, &own)[0].action, Action::MadeRunnable);
        read(&mut reader, &call("NtOpenProcess", &[0x50, 0x1fffff, 0, 77], vec![]));
        let steps = read(&mut reader, &call("NtWriteVirtualMemory", &[0x50, 0x1000, 0, 9], vec![]));
        assert_eq!((steps[0].action, steps[0].target.as_str(), steps[0].amount), (Action::WroteMemory, "#77", 9));
        assert_eq!(read(&mut reader, &call("NtCreateThreadEx", &[0x60, 0, 0, 0x50, 0x1000], vec![]))[0].action, Action::StartedThreadThere);
        assert_eq!(read(&mut reader, &call("NtQueueApcThread", &[0x60, 0x1000], vec![]))[0].action, Action::QueuedCallThere);
    }

    #[test]
    fn hides_secrets_of_command_lines_and_addresses() {
        let mut reader = Reader::new(10, false);
        let (program, line) = (wide(r"C:\a.exe"), wide("a.exe --password=hunter2 -v"));
        let started = call("NtCreateUserProcess", &[0x70_0000_004d, 0x74], vec![Name { arg: 8, is_cut: false, bytes: &program }, Name { arg: 8, is_cut: false, bytes: &line }]);
        let steps = read(&mut reader, &started);
        assert_eq!((steps[0].target.as_str(), steps[0].note.as_str(), steps[0].amount), (r"C:\a.exe", "a.exe --password=••• -v", 77));
    }

    #[test]
    fn reads_addresses_of_sockets_on_both_widths() {
        for (is_32, at) in [(false, 24), (true, 12)] {
            let mut reader = Reader::new(10, is_32);
            let mut bytes = vec![0; at];
            bytes.extend([2, 0, 1, 0xbb, 127, 0, 0, 1, 0, 0, 0, 0]);
            let steps = read(&mut reader, &call("NtDeviceIoControlFile", &[0x80, 0, 0, 0, 0, 0x12007], vec![Name { arg: 6, is_cut: false, bytes: &bytes }]));
            assert_eq!((steps[0].action, steps[0].target.as_str()), (Action::Connected, "127.0.0.1:443"));
            let steps = read(&mut reader, &call("NtDeviceIoControlFile", &[0x80, 0, 0, 0, 0, 0x1201f, 0, 0, 700], vec![]));
            assert_eq!((steps[0].action, steps[0].target.as_str(), steps[0].amount), (Action::Sent, "127.0.0.1:443", 700));
        }
    }

    #[test]
    fn numbers_of_actions_match_their_place() {
        assert!(Action::ALL.iter().enumerate().all(|(place, action)| *action as usize == place));
        assert!(Action::ALL.len() < 128 && Group::ALL.iter().enumerate().all(|(place, group)| *group as usize == place));
    }
}
