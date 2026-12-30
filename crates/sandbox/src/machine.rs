//! The machines that files run in: one of Hyper-V that is put back after each run, or Windows Sandbox, which forgets everything by itself.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Mutex, atomic::{AtomicBool, Ordering::Relaxed}},
    time::{Duration, Instant},
};

use residue_engine::{Setup, recording::Recording};
use residue_platform::{files::free_space, line, registry, system};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    host::{self, Live, Sample, Stage},
    progress::{self, Making, Plan, Work, gigabytes},
    words::{self, Ears, Mouth, Network, Preparing, ToHost, VERSION},
};

const HYPER_V: &str = include_str!("../machine/hyper-v.ps1");
const ANSWERS: &str = include_str!("../machine/answers.xml");
const FIRST: &str = include_str!("../machine/first.ps1");
/// What has to lie next to the app and goes into the machine.
const TOOLS: [&str; 5] = ["residue-guest.exe", "residue-worker.exe", "residue-probe64.dll", "residue-probe32.dll", "wintun.dll"];
/// Which of the two are switched on.
const ASK: &str = "Get-CimInstance Win32_OptionalFeature | Where-Object Name -in 'Microsoft-Hyper-V','Containers-DisposableClientVM' | ForEach-Object { [Console]::Out.WriteLine(('{0} {1}' -f $_.Name, $_.InstallState)) }";
/// In Hyper-V.
const NAME: &str = "Residue Sandbox";
const SPACE: u64 = 40 << 30;
const MINUTE: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Part {
    /// Can be switched on in Windows.
    Off,
    /// Switched on, but Windows has to start again.
    Restart,
    On,
    /// This Windows does not have it.
    Missing,
}

/// One of Hyper-V that Residue made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Machine {
    pub id: String,
    /// In Hyper-V.
    pub name: String,
    /// Seconds since 1970.
    #[ts(type = "number")]
    pub made: u64,
    /// The programs inside are older than this Residue.
    #[serde(default)]
    pub is_outdated: bool,
    /// An evaluation of Windows that is over. It turns itself off every hour.
    #[serde(default)]
    pub is_expired: bool,
    pub folder: String,
    pub windows: String,
    /// Of the programs inside.
    pub version: u32,
    /// False until its clean state is kept.
    pub is_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Sandboxes {
    pub hyper_v: Part,
    pub windows_sandbox: Part,
    pub machines: Vec<Machine>,
    /// What a run would use now: "Hyper-V", "Windows Sandbox", or nothing.
    pub uses: Option<&'static str>,
    /// Hyper-V only listens to administrators.
    pub needs_administrator: bool,
    /// Files that belong to Residue and are not there.
    pub missing: Vec<&'static str>,
    pub networks: Vec<Network>,
}

/// In tests, a run on this PC that only takes the sample of this project.
pub type Pretend = fn(&Setup) -> io::Result<(Ears, Mouth)>;

pub struct Machines {
    data: PathBuf,
    /// Next to the app.
    tools: PathBuf,
    pretend: Option<Pretend>,
    /// What is being made, and what went wrong the last time.
    making: Mutex<(Option<Work>, Option<String>)>,
    /// The machines that something runs in.
    busy: Mutex<HashSet<String>>,
}

/// A machine that nobody else uses meanwhile.
struct Claim<'a>(&'a Machines, String);

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        if let Ok(mut busy) = self.0.busy.lock() {
            busy.remove(&self.1);
        }
    }
}

/// Of memory, for one more machine next to others.
const ROOM: u64 = 5 << 30;
/// For the first start of one.
const LEAST: u64 = 4 << 30;
const EVALUATION: u64 = 90 * 24 * 3600;

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn failed(why: &str) -> io::Error {
    io::Error::other(why.to_owned())
}

/// Turned on or off again after a run, whatever happens in between.
struct Running<'a>(&'a Machines, &'a Machine);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let _ = self.0.hyper_v("end", self.1, &[], 2 * MINUTE, |_| {});
    }
}

/// The window of Windows Sandbox, and the folder it shares with us.
struct Shared {
    window: Option<Child>,
    folder: PathBuf,
}

impl Drop for Shared {
    fn drop(&mut self) {
        // The machine turns itself off after a run. This is for the others.
        if let Some(window) = &mut self.window {
            let since = Instant::now();
            while since.elapsed() < Duration::from_secs(20) && matches!(window.try_wait(), Ok(None)) {
                std::thread::sleep(Duration::from_millis(200));
            }
            let _ = window.kill();
            let _ = window.wait();
        }
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Machines {
    pub fn new(setup: &Setup, tools: &Path, pretend: Option<Pretend>) -> Self {
        Self { data: setup.data.join("sandbox"), tools: tools.to_owned(), pretend, making: Mutex::default(), busy: Mutex::default() }
    }

    fn file(&self) -> PathBuf {
        self.data.join("machines.json")
    }

    fn machines(&self) -> Vec<Machine> {
        let mut all: Vec<Machine> = fs::read(self.file()).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        for machine in &mut all {
            machine.is_outdated = machine.version != VERSION;
            machine.is_expired = machine.windows.contains("Evaluation") && now() > machine.made + EVALUATION;
        }
        all
    }

    fn machine(&self, id: &str) -> io::Result<Machine> {
        self.machines().into_iter().find(|machine| machine.id == id).ok_or_else(|| failed("There is no such machine"))
    }

    /// Adds it, replaces what is known about it, or forgets it.
    fn keep(&self, machine: &Machine, is_there: bool) -> io::Result<()> {
        let mut all = self.machines();
        let place = all.iter().position(|other| other.id == machine.id);
        match (place, is_there) {
            (Some(place), true) => all[place] = machine.clone(),
            (Some(place), false) => drop(all.remove(place)),
            (None, true) => all.push(machine.clone()),
            (None, false) => {}
        }
        fs::create_dir_all(&self.data)?;
        fs::write(self.file(), serde_json::to_vec(&all)?)
    }

    /// Nothing runs anywhere.
    pub fn is_free(&self) -> bool {
        self.busy.lock().map_or(true, |busy| busy.is_empty())
    }

    fn try_claim(&self, id: &str) -> Option<Claim<'_>> {
        let mut busy = self.busy.lock().ok()?;
        // Another one next to it needs its memory as well.
        if !busy.is_empty() && system::free_memory().is_some_and(|free| free < ROOM) {
            return None;
        }
        busy.insert(id.to_owned()).then(|| Claim(self, id.to_owned()))
    }

    /// Waits for the first of these that is free.
    fn claim(&self, ids: &[String], live: &Live) -> io::Result<Claim<'_>> {
        loop {
            if let Some(claim) = ids.iter().find_map(|id| self.try_claim(id)) {
                live.turn_to(Stage::Preparing);
                return Ok(claim);
            }
            if live.is_stopped() {
                return Err(failed("Stopped"));
            }
            live.turn_to(Stage::Waiting);
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    pub fn making(&self) -> Making {
        let Ok(making) = self.making.lock() else { return Making::default() };
        making.0.as_ref().map_or_else(|| Making { error: making.1.clone(), ..Making::default() }, Work::now)
    }

    /// Asks Windows, which takes a second.
    pub fn look(&self) -> Sandboxes {
        // In tests it is there but off, so that nothing of it is ever used.
        let mut states = (if self.pretend.is_some() { Part::Off } else { Part::Missing }, Part::Missing);
        let folder = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let has_machines = matches!(registry::look(r"HKLM\SYSTEM\CurrentControlSet\Services\vmms"), Ok(Some(_)));
        let window = Path::new(&folder).join(r"System32\WindowsSandbox.exe");
        if self.pretend.is_none() {
            let _ = system::script(ASK, &[], MINUTE, |line| {
                let state = |is_there| match line.rsplit(' ').next() {
                    Some("1") if is_there => Part::On,
                    Some("1") => Part::Restart,
                    Some("2") => Part::Off,
                    _ => Part::Missing,
                };
                if line.starts_with("Microsoft-Hyper-V ") {
                    states.0 = state(has_machines);
                } else if line.starts_with("Containers-") {
                    states.1 = state(window.is_file());
                }
            });
        }
        let machines = self.machines();
        let missing: Vec<&str> = if self.pretend.is_some() { vec![] } else { TOOLS.into_iter().filter(|tool| !self.tools.join(tool).is_file()).collect() };
        let is_whole = machines.iter().any(|machine| machine.is_ready);
        let uses = if self.pretend.is_some() { Some("Test") } else if states.0 == Part::On && is_whole { Some("Hyper-V") } else if states.1 == Part::On { Some("Windows Sandbox") } else { None };
        let has_card = !missing.contains(&"wintun.dll");
        Sandboxes {
            hyper_v: states.0,
            windows_sandbox: states.1,
            needs_administrator: self.pretend.is_none() && uses != Some("Windows Sandbox") && !system::is_administrator(),
            networks: [(Network::Off, true), (Network::Simulated, has_card), (Network::Real, has_card && uses == Some("Hyper-V"))].into_iter().filter(|(_, is_there)| *is_there).map(|(network, _)| network).collect(),
            machines,
            uses,
            missing,
        }
    }

    fn hyper_v(&self, what: &str, machine: &Machine, more: &[(&str, &str)], patience: Duration, hear: impl FnMut(&str)) -> io::Result<()> {
        if !system::is_administrator() {
            return Err(failed("Hyper-V needs administrator rights"));
        }
        let tools = TOOLS.map(|tool| self.tools.join(tool)).iter().filter(|tool| tool.is_file()).map(|tool| tool.to_string_lossy().into_owned()).collect::<Vec<_>>().join("|");
        let service = uuid(line::SERVICE_NUMBER);
        let mut words = vec![("RESIDUE_DO", what), ("RESIDUE_FOLDER", machine.folder.as_str()), ("RESIDUE_MACHINE", machine.id.as_str()), ("RESIDUE_NAME", machine.name.as_str()), ("RESIDUE_TOOLS", tools.as_str()), ("RESIDUE_SERVICE", service.as_str())];
        words.extend(more);
        system::script(HYPER_V, &words, patience, hear)
    }

    /// A machine keeps what it is given, so one without a part would stay without it.
    fn has_tools(&self) -> io::Result<()> {
        TOOLS.into_iter().find(|tool| !self.tools.join(tool).is_file()).map_or(Ok(()), |missing| Err(io::Error::other(format!("{missing} is missing"))))
    }

    fn change(&self, change: impl FnOnce(&mut Work)) {
        if let Ok(mut making) = self.making.lock() && let Some(work) = &mut making.0 {
            change(work);
        }
    }

    fn step(&self, step: &str) {
        self.change(|work| work.turn_to(step));
    }

    /// One at a time. What went wrong is kept for the window.
    fn at_work(&self, plan: Plan, work: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        {
            let mut making = self.making.lock().map_err(|_| failed("Restart Residue"))?;
            if making.0.is_some() {
                return Err(failed("Still busy with the machine"));
            }
            *making = (Some(Work::new(plan)), None);
        }
        let result = work();
        if let Ok(mut making) = self.making.lock() {
            *making = (None, result.as_ref().err().map(ToString::to_string));
        }
        result
    }

    /// Makes a machine from an image of Windows. That takes about a quarter of an hour.
    /// Whoever calls this has agreed to the licence of that Windows.
    pub fn make(&self, image: &str, folder: &str) -> io::Result<()> {
        self.at_work(progress::MAKE, || {
            if !Path::new(image).is_absolute() || !Path::new(image).is_file() || !Path::new(folder).is_absolute() || folder.starts_with(r"\\") {
                return Err(failed("Choose an image and a folder on this PC"));
            }
            let above = Path::new(folder).ancestors().find(|folder| folder.is_dir()).ok_or_else(|| failed("There is no such disk"))?;
            if free_space(above).is_some_and(|free| free < SPACE) {
                return Err(failed("It needs 40 GB of free space"));
            }
            self.has_tools()?;
            let others = self.machines();
            let name = (1..).map(|number| if number == 1 { NAME.to_owned() } else { format!("{NAME} {number}") }).find(|name| others.iter().all(|other| other.name != *name)).unwrap_or_default();
            let mut machine = Machine { id: String::new(), name, made: now(), is_outdated: false, is_expired: false, folder: folder.trim_end_matches('\\').to_owned(), windows: String::new(), version: VERSION, is_ready: false };
            let result = self.make_all(image, &mut machine);
            if result.is_err() {
                self.change(|work| work.instead("Cleaning up"));
                let _ = self.hyper_v("remove", &machine, &[], 10 * MINUTE, |_| {});
                let _ = self.keep(&machine, false);
            }
            result
        })
    }

    fn make_all(&self, image: &str, machine: &mut Machine) -> io::Result<()> {
        let (mut windows, mut size) = (String::new(), 0);
        // Always said, so that nothing from around this program is taken for it.
        let base = if residue_engine::ONLY_TESTS { std::env::var("RSTEST_BASE").unwrap_or_default() } else { String::new() };
        self.hyper_v("disk", machine, &[("RESIDUE_BASE", &base), ("RESIDUE_IMAGE", image), ("RESIDUE_ANSWERS", ANSWERS), ("RESIDUE_FIRST", FIRST)], 120 * MINUTE, |line| match line.split_once(':') {
            Some(("windows", name)) => name.clone_into(&mut windows),
            Some(("size", bytes)) => size = bytes.parse().unwrap_or(0),
            Some(("step", "disk")) => self.step(progress::DISK),
            Some(("step", "unpack")) => self.step(progress::UNPACKING),
            Some(("step", "boot")) => self.step(progress::BOOT),
            Some(("share", percent)) => if let Ok(percent) = percent.parse::<f64>() {
                self.change(|work| {
                    work.measured(percent / 100.0);
                    work.say(if size > 0 { gigabytes(percent / 100.0, size) } else { format!("{percent} %") });
                });
            },
            _ => {}
        })?;
        machine.windows = windows;
        self.step(progress::MACHINE);
        let mut id = String::new();
        self.hyper_v("machine", machine, &[], 5 * MINUTE, |line| if let Some(name) = line.strip_prefix("machine:") { name.clone_into(&mut id) })?;
        machine.id = id;
        self.keep(machine, true)?;
        self.first_start(machine)
    }

    /// Lets Windows set itself up, and keeps the moment in which everything is ready.
    fn first_start(&self, machine: &mut Machine) -> io::Result<()> {
        // Everything before this would be lost for a few open apps.
        let since = Instant::now();
        while system::free_memory().is_some_and(|free| free < LEAST) && since.elapsed() < 15 * MINUTE {
            self.change(|work| work.instead("Waiting for 4 GB of free memory. Close some apps"));
            std::thread::sleep(Duration::from_secs(2));
        }
        // Whichever of the two is in the plan.
        self.step(progress::FIRST);
        self.step(progress::STARTING);
        self.change(Work::goes_on);
        self.hyper_v("start", machine, &[], 5 * MINUTE, |_| {})?;
        let answer = self.first_answer(machine);
        if let Err(error) = answer {
            let _ = self.hyper_v("end", machine, &[], 2 * MINUTE, |_| {});
            return Err(error);
        }
        self.step(progress::KEEPING);
        // The line is given up, and the machine waits for the next call.
        drop(answer);
        std::thread::sleep(Duration::from_secs(5));
        self.hyper_v("keep", machine, &[], 15 * MINUTE, |_| {})?;
        machine.is_ready = true;
        machine.version = VERSION;
        self.keep(machine, true)
    }

    /// Waits for the machine while it starts for the first time, and follows what it does meanwhile.
    fn first_answer(&self, machine: &Machine) -> io::Result<(Ears, Mouth)> {
        let (is_off, watched) = (AtomicBool::new(false), self.data.join("watched"));
        fs::create_dir_all(&self.data)?;
        fs::write(&watched, "")?;
        std::thread::scope(|scope| {
            scope.spawn(|| self.follow(machine, &watched, &is_off));
            let answer = until_ready(120 * MINUTE, |patience| self.call(machine, patience, || is_off.load(Relaxed)), |now| self.change(|work| {
                work.turn_to(if now.is_reading { progress::READING } else { progress::QUIET });
                work.say(if now.is_reading { "Files and registry".into() } else { format!("Processor {} %, disk {} %. Quiet for {} of {} seconds", now.processor, now.disk, now.quiet.min(now.needed), now.needed) });
            }));
            // Then nobody looks any more.
            let _ = fs::remove_file(&watched);
            if answer.is_err() && is_off.load(Relaxed) { Err(failed("The machine turned itself off")) } else { answer }
        })
    }

    /// Windows says nothing while it sets itself up. How long it runs and when it starts again can be seen from outside.
    fn follow(&self, machine: &Machine, watched: &Path, is_off: &AtomicBool) {
        let (mut before, mut starts, mut off) = (0, 0, 0);
        let process = std::process::id().to_string();
        let _ = self.hyper_v("follow", machine, &[("RESIDUE_WATCHED", &watched.to_string_lossy()), ("RESIDUE_PROCESS", &process)], 125 * MINUTE, |line| {
            let mut words = line.split(' ');
            let (Some("up"), Some(state), Some(up), Some(processor)) = (words.next(), words.next(), words.next().and_then(|up| up.parse::<u32>().ok()), words.next()) else { return };
            off = if state == "Running" { 0 } else { off + 1 };
            is_off.store(off >= 5, Relaxed);
            if off > 0 {
                return;
            }
            starts += u32::from(up < before);
            before = up;
            self.change(|work| {
                match starts {
                    0 => {}
                    1 => work.turn_to(progress::SETUP),
                    _ => work.turn_to(progress::AGAIN),
                }
                if work.is_waiting() {
                    let times = match starts { 0 => String::new(), 1 => ", restarted once".into(), times => format!(", restarted {times} times") };
                    work.say(format!("Processor {processor} %, running for {}:{:02}{times}", up / 60, up % 60));
                }
            });
        });
    }

    fn call(&self, machine: &Machine, patience: Duration, should_end: impl Fn() -> bool) -> io::Result<(Ears, Mouth)> {
        let id = u128::from_str_radix(&machine.id.replace('-', ""), 16).map_err(|_| failed("The machine is unknown"))?;
        words::over_stream(line::call(id, patience, should_end)?)
    }

    /// Puts the programs of this version into the machine.
    pub fn update(&self, id: &str) -> io::Result<()> {
        self.at_work(progress::UPDATE, || {
            let mut machine = self.machine(id)?;
            let _claim = self.try_claim(id).ok_or_else(|| failed("Something runs in it"))?;
            self.has_tools()?;
            self.hyper_v("update", &machine, &[], 30 * MINUTE, |_| {})?;
            machine.is_ready = false;
            self.keep(&machine, true)?;
            self.first_start(&mut machine)
        })
    }

    pub fn remove(&self, id: &str) -> io::Result<()> {
        self.at_work(progress::REMOVE, || {
            let machine = self.machine(id)?;
            let _claim = self.try_claim(id).ok_or_else(|| failed("Something runs in it"))?;
            self.hyper_v("remove", &machine, &[], 20 * MINUTE, |_| {})?;
            self.keep(&machine, false)
        })
    }

    /// Runs a file from its start to its end. `sample.machine` is filled in here.
    pub fn run(&self, setup: &Setup, mut sample: Sample, live: &Live) -> io::Result<Recording> {
        host::check(&sample.options, sample.link.as_deref())?;
        if let Some(pretend) = self.pretend {
            let _claim = self.claim(&["test".to_owned()], live)?;
            // The end of the line on this PC refuses everything that is not a test.
            sample.machine = "Test".into();
            return host::run(pretend(setup)?, setup, &sample, live);
        }
        let about = self.look();
        if !about.networks.contains(&sample.options.network) {
            return Err(failed("This network is not possible here"));
        }
        let uses = about.uses.ok_or_else(|| failed("There is no sandbox yet. Set one up in the settings"))?;
        uses.clone_into(&mut sample.machine);
        match uses {
            "Hyper-V" => {
                let wanted = &sample.options.machine;
                let ready: Vec<String> = about.machines.iter().filter(|machine| machine.is_ready && (wanted.is_empty() || machine.id == *wanted)).filter(|machine| !machine.is_outdated).map(|machine| machine.id.clone()).collect();
                if ready.is_empty() {
                    return Err(failed("Update the machine in the settings first"));
                }
                let claim = self.claim(&ready, live)?;
                let machine = self.machine(&claim.1)?;
                let _running = Running(self, &machine);
                let network = if sample.options.network == Network::Real { "Real" } else { "None" };
                self.hyper_v("begin", &machine, &[("RESIDUE_NETWORK", network)], 5 * MINUTE, |_| {})?;
                let line = self.call(&machine, 3 * MINUTE, || live.is_stopped())?;
                host::run(line, setup, &sample, live)
            }
            _ => {
                let _claim = self.claim(&["windows".to_owned()], live)?;
                let (_shared, line) = self.windows_sandbox()?;
                host::run(line, setup, &sample, live)
            }
        }
    }

    /// Starts Windows Sandbox. It has no network card at all, no clipboard and only one shared folder that can be written to.
    fn windows_sandbox(&self) -> io::Result<(Shared, (Ears, Mouth))> {
        let folder = self.data.join(format!("run-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("line"))?;
        fs::create_dir_all(folder.join("tools"))?;
        let mut shared = Shared { window: None, folder };
        for tool in TOOLS {
            if self.tools.join(tool).is_file() {
                fs::copy(self.tools.join(tool), shared.folder.join("tools").join(tool))?;
            }
        }
        let file = shared.folder.join("residue.wsb");
        fs::write(&file, plan(&shared.folder.to_string_lossy()))?;
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        shared.window = Some(Command::new(format!(r"{windows}\System32\WindowsSandbox.exe")).arg(&file).spawn()?);
        let line = words::over_folder(&shared.folder.join("line"), true, 10 * MINUTE)?;
        Ok((shared, line))
    }
}

/// Calls until the machine says that it is ready. Until then it may answer, tell how far it is, and hang up.
fn until_ready(patience: Duration, mut call: impl FnMut(Duration) -> io::Result<(Ears, Mouth)>, mut hear: impl FnMut(Preparing)) -> io::Result<(Ears, Mouth)> {
    let since = Instant::now();
    loop {
        let mut line = call(patience.saturating_sub(since.elapsed()))?;
        loop {
            match line.0.hear() {
                Ok(ToHost::Ready(VERSION, _)) => return Ok(line),
                Ok(ToHost::Preparing(now)) => hear(now),
                Ok(_) => return Err(failed("The machine does not answer as it should")),
                Err(error) if since.elapsed() >= patience => return Err(error),
                Err(_) => break,
            }
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// The file that Windows Sandbox is started with.
fn plan(folder: &str) -> String {
    let folder = folder.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<Configuration>
  <Networking>Disable</Networking>
  <VGpu>Disable</VGpu>
  <AudioInput>Disable</AudioInput>
  <VideoInput>Disable</VideoInput>
  <ClipboardRedirection>Disable</ClipboardRedirection>
  <PrinterRedirection>Disable</PrinterRedirection>
  <MemoryInMB>4096</MemoryInMB>
  <MappedFolders>
    <MappedFolder><HostFolder>{folder}\tools</HostFolder><SandboxFolder>C:\Residue\tools</SandboxFolder><ReadOnly>true</ReadOnly></MappedFolder>
    <MappedFolder><HostFolder>{folder}\line</HostFolder><SandboxFolder>C:\Residue\line</SandboxFolder><ReadOnly>false</ReadOnly></MappedFolder>
  </MappedFolders>
  <LogonCommand><Command>C:\Residue\tools\residue-guest.exe folder C:\Residue\line</Command></LogonCommand>
</Configuration>
"#
    )
}

fn uuid(number: u128) -> String {
    let hex = format!("{number:032x}");
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_plans_are_written_the_usual_way() {
        assert_eq!(uuid(line::SERVICE_NUMBER), "00007265-facb-11e6-bd58-64006a7986d3");
        let plan = plan(r"C:\A & B");
        assert!(plan.contains(r"C:\A &amp; B\line") && plan.contains("<Networking>Disable"));
    }

    #[test]
    fn windows_says_what_is_switched_on() {
        let mut lines = vec![];
        system::script(ASK, &[], MINUTE, |line| lines.push(line.to_owned())).unwrap();
        assert!(lines.iter().all(|line| line.rsplit_once(' ').is_some_and(|(name, state)| !name.is_empty() && state.parse::<u32>().is_ok())), "{lines:?}");
    }

    /// Both ends of the way to a new machine: it answers while it prepares itself, hangs up, and is ready at the next call.
    #[test]
    fn a_machine_that_prepares_itself_says_so() {
        let door = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        door.set_nonblocking(true).unwrap();
        let place = door.local_addr().unwrap();
        let accept = |_| match door.accept() {
            Ok((call, _)) => call.set_nonblocking(false).map(|()| Some(call)),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(error),
        };
        let mut heard = vec![];
        std::thread::scope(|scope| {
            scope.spawn(|| {
                crate::inside::telling(accept, |tell| for quiet in [5, 60] {
                    tell(Preparing { is_reading: quiet == 60, processor: 7, disk: 9, quiet, needed: 60 });
                    std::thread::sleep(Duration::from_millis(1500));
                });
                let call = loop {
                    if let Some(call) = accept(MINUTE).unwrap() { break call }
                    std::thread::sleep(Duration::from_millis(20));
                };
                let (mut ears, mut mouth) = words::over_stream(call).unwrap();
                mouth.say(&ToHost::Ready(VERSION, "Windows".into())).unwrap();
                assert_eq!(ears.hear::<words::ToGuest>().unwrap(), words::ToGuest::Bye);
            });
            let call = |_| words::over_stream(std::net::TcpStream::connect(place)?);
            let mut line = until_ready(MINUTE, call, |now| heard.push(now)).unwrap();
            line.1.say(&words::ToGuest::Bye).unwrap();
        });
        heard.dedup();
        assert_eq!(heard.iter().map(|now| (now.quiet, now.is_reading)).collect::<Vec<_>>(), [(5, false), (60, true)]);
        // One that never gets ready does not keep us forever.
        assert!(until_ready(Duration::ZERO, |_| Err(failed("nobody")), |_| {}).is_err());
    }

    #[test]
    fn only_a_machine_runs_the_inside() {
        assert!(!crate::inside::is_machine());
        assert!(crate::inside::run(None).is_err());
    }
}
