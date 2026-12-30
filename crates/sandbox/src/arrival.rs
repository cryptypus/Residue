//! Brings the Windows for the sandbox here from Microsoft, in the background, and makes a machine of it. It goes on where it was after a restart.

use std::{
    collections::HashMap,
    fs,
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Mutex, atomic::{AtomicBool, Ordering}},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
use std::os::windows::process::CommandExt;

use residue_engine::{Setup, store};
use residue_platform::files::free_space;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::machine::{Machines, Part};

/// Windows 11 Enterprise for 90 days, 64-bit, English. A fixed address of the Evaluation Center.
const LINK: &str = "https://go.microsoft.com/fwlink/?LinkId=2382600&clcid=0x409&culture=en-us&country=us";
/// What Microsoft says about it, with its terms.
pub const ABOUT: &str = "https://www.microsoft.com/en-us/evalcenter/evaluate-windows-11-enterprise";
/// Where Microsoft offers the regular Windows 11 ISO in a browser.
pub const DOWNLOAD_PAGE: &str = "https://www.microsoft.com/software-download/windows11";
/// For the machine, next to what is loaded.
const SPACE: u64 = 40 << 30;
const LEAST_FREE: u64 = 3 << 30;
/// So many times in a row nothing may arrive.
const MOST_TRIES: u32 = 8;
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Where it comes from. Tests have a server of their own.
#[derive(Debug, Clone)]
pub struct Origin {
    pub link: String,
    pub is_test: bool,
}

impl Default for Origin {
    fn default() -> Self {
        Self { link: LINK.into(), is_test: false }
    }
}

/// What the person has agreed to, on disk until it is done.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Plan {
    /// An image of the person, or where ours goes. Empty while waiting for a browser download.
    image: PathBuf,
    is_ours: bool,
    /// True while watching the Downloads folder for a Windows 11 ISO downloaded in the browser.
    #[serde(default)]
    watches_downloads: bool,
    /// Seconds since 1970 when setup began, so older unrelated ISOs are ignored.
    #[serde(default)]
    begun: u64,
    /// Folder to watch in tests; otherwise the person's Downloads folder.
    #[serde(default)]
    downloads: Option<PathBuf>,
    folder: String,
    is_paused: bool,
    /// Of ours: where it lies and how large it is.
    address: String,
    all: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export, rename = "ArrivalStep")]
#[serde(rename_all = "camelCase")]
pub enum Step {
    /// Nothing is planned.
    #[default]
    None,
    /// Waiting for a regular Windows 11 ISO to finish downloading in the browser.
    Waiting,
    Loading,
    Paused,
    /// Windows is here. The machine needs an administrator, or Hyper-V.
    Ready,
    Making,
    Failed,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Arriving {
    pub step: Step,
    #[ts(type = "number")]
    pub done: u64,
    /// 0 until it is known.
    #[ts(type = "number")]
    pub all: u64,
    /// Bytes in a second.
    #[ts(type = "number")]
    pub speed: u64,
    pub error: Option<String>,
}

pub struct Arrival {
    file: PathBuf,
    origin: Origin,
    now: Mutex<Arriving>,
    is_busy: AtomicBool,
    should_stop: AtomicBool,
}

struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Ends with us, whatever happens.
struct Loader(Child, #[allow(dead_code)] Option<residue_platform::cage::Leash>);

impl Drop for Loader {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn failed(why: &str) -> io::Error {
    io::Error::other(why.to_owned())
}

/// The last answer of several, and where it came from.
fn read_head(text: &str) -> Option<(String, u64)> {
    let (heads, address) = text.trim_end().rsplit_once('\n')?;
    let last = heads.replace('\r', "");
    let last = last.trim_end().rsplit("\n\n").next()?;
    let size = last.lines().filter_map(|line| line.split_once(':')).find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))?.1.trim().parse().ok()?;
    Some((address.trim().to_owned(), size))
}

/// Only Microsoft is asked, wherever the link leads.
fn is_of_microsoft(address: &str) -> bool {
    let host = address.strip_prefix("https://").and_then(|rest| rest.split(['/', '?', '#']).next()).unwrap_or_default().to_ascii_lowercase();
    !host.contains(['@', ':']) && host.ends_with(".microsoft.com")
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn modified_secs(about: &fs::Metadata) -> u64 {
    about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_secs())
}

/// ISO-9660 ("CD001") or UDF ("BEA01", used by Microsoft's Windows 11 ISO) at sector 16.
fn is_disc_image(path: &Path) -> bool {
    let mut mark = [0; 5];
    fs::File::open(path).and_then(|mut file| {
        file.seek(io::SeekFrom::Start(0x8001))?;
        file.read_exact(&mut mark)
    }).is_ok() && matches!(&mark, b"CD001" | b"BEA01")
}

fn looks_like_windows_iso(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.ends_with(".iso") && (lower.contains("win11") || lower.contains("windows11") || lower.contains("windows_11") || lower.contains("windows 11") || lower.contains("win_11"))
}

fn looks_like_browser_part(name: &str, size: u64) -> bool {
    let lower = name.to_ascii_lowercase();
    let is_part = lower.ends_with(".crdownload") || lower.ends_with(".part") || lower.ends_with(".tmp");
    is_part && (lower.contains("win11") || lower.contains("windows11") || lower.contains("windows_11") || lower.contains(".iso.") || (lower.starts_with("unconfirmed") && size >= 50 << 20))
}

impl Arrival {
    pub fn new(setup: &Setup, origin: Origin) -> Self {
        let own = Self { file: setup.data.join("sandbox").join("plan.json"), origin, now: Mutex::default(), is_busy: AtomicBool::new(false), should_stop: AtomicBool::new(false) };
        if let Some(plan) = own.plan() {
            let done = own.size(&plan);
            let step = if plan.watches_downloads && plan.image.as_os_str().is_empty() {
                Step::Waiting
            } else if plan.is_paused {
                Step::Paused
            } else if (done == plan.all && done > 0) || (!plan.is_ours && plan.image.is_file()) {
                Step::Ready
            } else {
                Step::Loading
            };
            own.change(|now| *now = Arriving { step, done, all: plan.all, ..Arriving::default() });
        }
        own
    }

    pub fn now(&self) -> Arriving {
        self.now.lock().map(|now| now.clone()).unwrap_or_default()
    }

    fn change(&self, change: impl FnOnce(&mut Arriving)) {
        if let Ok(mut now) = self.now.lock() {
            change(&mut now);
        }
    }

    fn plan(&self) -> Option<Plan> {
        store::read_json(&self.file).ok()
    }

    fn keep(&self, plan: &Plan) -> io::Result<()> {
        fs::create_dir_all(self.file.parent().unwrap_or(Path::new(".")))?;
        store::write_json(&self.file, plan)
    }

    fn part(plan: &Plan) -> PathBuf {
        plan.image.with_extension("part")
    }

    fn size(&self, plan: &Plan) -> u64 {
        [&plan.image, &Self::part(plan)].into_iter().find_map(|file| fs::metadata(file).ok()).map_or(0, |about| about.len())
    }

    /// The folder on the disk with the most space.
    pub fn suggest() -> String {
        let disks = (b'C'..=b'Z').map(|letter| format!("{}:\\", letter as char)).filter(|disk| residue_platform::files::is_fixed(disk));
        let best = disks.max_by_key(|disk| free_space(Path::new(disk)).unwrap_or(0)).unwrap_or_else(|| r"C:\".into());
        format!("{best}Residue Sandbox")
    }

    fn validate_folder(&self, folder: &str, extra_space: u64) -> io::Result<String> {
        let folder = folder.trim().trim_end_matches('\\');
        if self.is_busy.load(Ordering::Acquire) {
            return Err(failed("It is under way already"));
        }
        if !Path::new(folder).is_absolute() || folder.starts_with(r"\\") {
            return Err(failed("Choose a folder on this PC"));
        }
        let above = Path::new(folder).ancestors().find(|folder| folder.is_dir()).ok_or_else(|| failed("There is no such disk"))?;
        if Path::new(folder).read_dir().is_ok_and(|mut inside| inside.next().is_some()) {
            return Err(failed("The folder is not empty"));
        }
        let needed = SPACE + extra_space;
        if !self.origin.is_test && free_space(above).is_some_and(|free| free < needed) {
            return Err(failed(&format!("It needs {} GB of free space", needed >> 30)));
        }
        Ok(folder.into())
    }

    /// Writes down what to do. The person has accepted the terms of Windows before this. `go_on` does it.
    pub fn plan_for(&self, image: Option<&str>, folder: &str) -> io::Result<()> {
        let folder = self.validate_folder(folder, if image.is_none() { 9 << 30 } else { 0 })?;
        let plan = match image {
            Some(image) if Path::new(image).is_absolute() && Path::new(image).is_file() => Plan { image: image.into(), is_ours: false, watches_downloads: false, begun: now_secs(), downloads: None, folder, is_paused: false, address: String::new(), all: 0 },
            Some(_) => return Err(failed("The image is not there")),
            // Next to the machine, because its folder has to be empty.
            None => Plan { image: Path::new(&format!("{folder} download")).join("windows.iso"), is_ours: true, watches_downloads: false, begun: now_secs(), downloads: None, folder, is_paused: false, address: String::new(), all: 0 },
        };
        self.keep(&plan)?;
        self.change(|now| *now = Arriving { step: if plan.is_ours { Step::Loading } else { Step::Ready }, ..Arriving::default() });
        Ok(())
    }

    /// Watches the Downloads folder for a regular Windows 11 ISO downloaded in the browser.
    pub fn plan_normal(&self, folder: &str, downloads: Option<PathBuf>) -> io::Result<()> {
        let folder = self.validate_folder(folder, 0)?;
        let plan = Plan { image: PathBuf::new(), is_ours: false, watches_downloads: true, begun: now_secs(), downloads, folder, is_paused: false, address: String::new(), all: 0 };
        self.keep(&plan)?;
        self.change(|now| *now = Arriving { step: Step::Waiting, ..Arriving::default() });
        Ok(())
    }

    /// Picks a file manually while waiting for a browser download.
    pub fn use_image(&self, image: &str) -> io::Result<()> {
        if !Path::new(image).is_absolute() || !Path::new(image).is_file() {
            return Err(failed("The image is not there"));
        }
        self.stop();
        let mut plan = self.plan().ok_or_else(|| failed("Nothing is planned"))?;
        plan.image = image.into();
        plan.watches_downloads = false;
        plan.is_paused = false;
        self.keep(&plan)?;
        self.change(|now| *now = Arriving { step: Step::Ready, ..Arriving::default() });
        Ok(())
    }

    /// Stops loading. What is here stays.
    pub fn pause(&self) -> io::Result<()> {
        if let Some(mut plan) = self.plan() {
            plan.is_paused = true;
            self.keep(&plan)?;
        }
        self.should_stop.store(true, Ordering::Release);
        self.change(|now| if now.step == Step::Loading { (now.step, now.speed) = (Step::Paused, 0) });
        Ok(())
    }

    pub fn resume(&self) -> io::Result<()> {
        let mut plan = self.plan().ok_or_else(|| failed("Nothing is planned"))?;
        plan.is_paused = false;
        self.keep(&plan)?;
        // Said at once, because the loader before may still be ending.
        self.change(|now| if now.step == Step::Paused { now.step = if plan.is_ours { Step::Loading } else { Step::Ready } });
        Ok(())
    }

    /// Gives it up, and deletes what was loaded. An image of the person stays.
    pub fn cancel(&self) -> io::Result<()> {
        self.stop();
        if self.is_busy.load(Ordering::Acquire) {
            return Err(failed("The machine is being made"));
        }
        if let Some(plan) = self.plan() {
            Self::clear(&plan);
            fs::remove_file(&self.file)?;
        }
        self.change(|now| *now = Arriving::default());
        Ok(())
    }

    fn clear(plan: &Plan) {
        if plan.is_ours {
            let _ = fs::remove_file(Self::part(plan));
            let _ = fs::remove_file(&plan.image);
            // Only if it is empty.
            let _ = plan.image.parent().map(fs::remove_dir);
        }
    }

    /// For the end of the app. Waits a moment for the loader.
    pub fn stop(&self) {
        self.should_stop.store(true, Ordering::Release);
        let since = Instant::now();
        while self.now().step != Step::Making && self.is_busy.load(Ordering::Acquire) && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Does whatever is left of the plan, as far as that is possible now. Takes as long as it takes.
    pub fn go_on(&self, machines: &Machines) {
        // One that was just paused may still be ending.
        let since = Instant::now();
        while self.is_busy.swap(true, Ordering::AcqRel) {
            if !self.should_stop.load(Ordering::Acquire) || since.elapsed() > Duration::from_secs(10) {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _busy = Busy(&self.is_busy);
        self.should_stop.store(false, Ordering::Release);
        let Some(mut plan) = self.plan().filter(|plan| !plan.is_paused) else { return };
        let result = (if plan.watches_downloads && plan.image.as_os_str().is_empty() {
            self.wait_for_download(&mut plan)
        } else {
            self.load(&mut plan)
        })
        .and_then(|is_here| if is_here {
            self.make(&plan, machines)
        } else {
            // The last word is here, whatever the loader has said since. Unless it is to go on already.
            if let Some(latest) = self.plan() && latest.is_paused {
                self.change(|now| (now.step, now.speed) = (Step::Paused, 0));
            }
            Ok(())
        });
        if let Err(error) = result {
            self.change(|now| (now.step, now.speed, now.error) = (Step::Failed, 0, Some(error.to_string())));
        }
    }

    /// Watches the Downloads folder until a regular Windows 11 ISO finishes downloading.
    fn wait_for_download(&self, plan: &mut Plan) -> io::Result<bool> {
        let folder = plan.downloads.clone().or_else(residue_platform::files::downloads).ok_or_else(|| failed("Downloads folder could not be found"))?;
        let min_size = if self.origin.is_test { 1 << 20 } else { 2 << 30 };
        let poll = if self.origin.is_test { Duration::from_millis(100) } else { Duration::from_secs(1) };
        let mut seen: HashMap<PathBuf, u64> = HashMap::new();
        let mut past: Vec<(Instant, u64)> = Vec::new();
        self.change(|now| *now = Arriving { step: Step::Waiting, ..Arriving::default() });
        loop {
            if self.should_stop.load(Ordering::Acquire) {
                return Ok(false);
            }
            let mut active_bytes = 0u64;
            if let Ok(entries) = fs::read_dir(&folder) {
                let mut candidates = Vec::new();
                for entry in entries.flatten() {
                    let path = entry.path();
                    let Ok(about) = entry.metadata() else { continue };
                    if !about.is_file() {
                        continue;
                    }
                    let size = about.len();
                    let modified = modified_secs(&about);
                    if modified < plan.begun.saturating_sub(5) {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if looks_like_browser_part(&name, size) {
                        active_bytes = active_bytes.max(size);
                    } else if size >= min_size && (self.origin.is_test && name.to_ascii_lowercase().ends_with(".iso") || looks_like_windows_iso(&name)) {
                        candidates.push((path, size));
                    }
                }
                for (path, size) in candidates {
                    let has_part = ["crdownload", "part"].into_iter().any(|ext| PathBuf::from(format!("{}.{ext}", path.display())).exists());
                    if has_part {
                        continue;
                    }
                    let was_same = seen.insert(path.clone(), size) == Some(size);
                    if was_same && is_disc_image(&path) {
                        plan.image = path;
                        plan.watches_downloads = false;
                        plan.all = size;
                        self.keep(plan)?;
                        return Ok(true);
                    }
                }
            }
            if active_bytes > 0 {
                past.push((Instant::now(), active_bytes));
                past.retain(|(time, _)| time.elapsed() < Duration::from_secs(10));
                let speed = past.first().map_or(0, |(time, then)| (active_bytes.saturating_sub(*then) as f64 / time.elapsed().as_secs_f64().max(0.5)) as u64);
                self.change(|now| (now.step, now.done, now.all, now.speed, now.error) = (Step::Waiting, active_bytes, 0, speed, None));
            } else {
                past.clear();
                self.change(|now| (now.step, now.done, now.all, now.speed, now.error) = (Step::Waiting, 0, 0, 0, None));
            }
            std::thread::sleep(poll);
        }
    }

    fn make(&self, plan: &Plan, machines: &Machines) -> io::Result<()> {
        self.change(|now| (now.step, now.speed, now.error) = (Step::Ready, 0, None));
        let about = machines.look();
        if about.hyper_v != Part::On || about.needs_administrator {
            return Ok(());
        }
        self.change(|now| now.step = Step::Making);
        let made = machines.make(&plan.image.to_string_lossy(), &plan.folder);
        if let Err(error) = &made {
            if plan.is_ours && error.to_string().contains("damaged") {
                Self::clear(plan);
            }
            return made;
        }
        Self::clear(plan);
        fs::remove_file(&self.file)?;
        self.change(|now| *now = Arriving::default());
        Ok(())
    }

    fn curl(&self) -> Command {
        #[cfg(windows)]
        let mut command = {
            let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            Command::new(format!(r"{windows}\System32\curl.exe"))
        };
        #[cfg(not(windows))]
        let mut command = Command::new("curl");
        let ways = if self.origin.is_test { "=http,https" } else { "=https" };
        // First, so that no settings of the person change what it does.
        command.arg("--disable").args(["--silent", "--show-error", "--fail", "--location", "--connect-timeout", "30", "--proto", ways, "--proto-redir", ways]);
        #[cfg(windows)]
        command.creation_flags(NO_WINDOW);
        command.stdin(Stdio::null());
        command
    }

    fn ask(&self) -> io::Result<(String, u64)> {
        let answer = self.curl().args(["--head", "--max-time", "90", "--write-out", "\n%{url_effective}", "--url", &self.origin.link]).output()?;
        if !answer.status.success() {
            let why = String::from_utf8_lossy(&answer.stderr);
            return Err(failed(&format!("Microsoft does not answer: {}", why.lines().next().unwrap_or("no connection").trim())));
        }
        let (address, all) = read_head(&String::from_utf8_lossy(&answer.stdout)).ok_or_else(|| failed("Microsoft does not say how large it is"))?;
        if !self.origin.is_test && !(is_of_microsoft(&address) && (2 << 30..20 << 30).contains(&all)) {
            return Err(failed("The link leads somewhere else now. Choose an own image"));
        }
        Ok((address, all))
    }

    /// True if the image is here, false if it was stopped.
    fn load(&self, plan: &mut Plan) -> io::Result<bool> {
        if !plan.is_ours || (plan.all > 0 && fs::metadata(&plan.image).is_ok_and(|about| about.len() == plan.all)) {
            return Ok(true);
        }
        self.change(|now| (now.step, now.error) = (Step::Loading, None));
        let part = Self::part(plan);
        fs::create_dir_all(part.parent().unwrap_or(Path::new(".")))?;
        let size = || fs::metadata(&part).map_or(0, |about| about.len());
        let (mut tries, mut problem) = (0, None);
        while tries < MOST_TRIES {
            if self.should_stop.load(Ordering::Acquire) {
                return Ok(false);
            }
            if tries > 0 {
                self.change(|now| now.speed = 0);
                let since = Instant::now();
                while since.elapsed() < Duration::from_secs(if self.origin.is_test { 0 } else { u64::from(tries) * 5 }) && !self.should_stop.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
            let before = size();
            match self.ask() {
                Err(error) => problem = Some(error),
                Ok((address, all)) => {
                    // Another edition since then. The two halves would not fit.
                    if (plan.all > 0 && (plan.all != all || plan.address != address)) || before > all {
                        let _ = fs::remove_file(&part);
                    }
                    (plan.address, plan.all) = (address, all);
                    self.keep(plan)?;
                    if size() < all {
                        match self.fetch(plan, &part) {
                            Ok(true) => {}
                            Ok(false) => return Ok(false),
                            Err(error) => problem = Some(error),
                        }
                    }
                    if size() == all {
                        return self.settle(plan, &part).map(|()| true);
                    }
                }
            }
            tries = if size() > before { 1 } else { tries + 1 };
        }
        Err(problem.unwrap_or_else(|| failed("Nothing arrives any more")))
    }

    fn settle(&self, plan: &Plan, part: &Path) -> io::Result<()> {
        // Every disc image says so here. Its pieces are compared with their checksums when Windows is unpacked.
        if !is_disc_image(part) {
            fs::remove_file(part)?;
            return Err(failed("What arrived is no Windows image"));
        }
        fs::rename(part, &plan.image)
    }

    /// Loads from where it was. False if it was stopped.
    fn fetch(&self, plan: &Plan, part: &Path) -> io::Result<bool> {
        let mut command = self.curl();
        // Slower than this for so long, it begins anew.
        command.args(["--continue-at", "-", "--speed-limit", "2000", "--speed-time", "60", "--output"]).arg(part).args(["--url", &plan.address]);
        let child = command.stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        let leash = residue_platform::cage::Leash::new(&child).ok();
        let mut loader = Loader(child, leash);
        let mut past: Vec<(Instant, u64)> = vec![];
        loop {
            if self.should_stop.load(Ordering::Acquire) {
                return Ok(false);
            }
            let done = fs::metadata(part).map_or(0, |about| about.len());
            past.push((Instant::now(), done));
            past.retain(|(time, _)| time.elapsed() < Duration::from_secs(10));
            let speed = past.first().map_or(0, |(time, then)| (done.saturating_sub(*then) as f64 / time.elapsed().as_secs_f64().max(0.5)) as u64);
            self.change(|now| (now.step, now.done, now.all, now.speed) = (Step::Loading, done, plan.all, speed));
            if let Some(end) = loader.0.try_wait()? {
                if end.success() {
                    return Ok(true);
                }
                let mut why = String::new();
                let _ = loader.0.stderr.take().map(|pipe| pipe.take(4096).read_to_string(&mut why));
                return Err(failed(why.lines().next().map_or("The download broke off", str::trim)));
            }
            if free_space(part.parent().unwrap_or(part)).is_some_and(|free| free < LEAST_FREE) {
                return Err(failed("The disk is almost full"));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_microsoft_is_asked() {
        for good in ["https://software-static.download.prss.microsoft.com/dbazure/a.iso", "https://download.microsoft.com/a"] {
            assert!(is_of_microsoft(good), "{good}");
        }
        for bad in ["http://download.microsoft.com/a", "https://microsoft.com.evil.example/a", "https://evilmicrosoft.com/a", "https://a.microsoft.com@evil.example/a", "https://evil.example/?a.microsoft.com", "https://a.microsoft.com:81/x"] {
            assert!(!is_of_microsoft(bad), "{bad}");
        }
    }

    #[test]
    fn the_last_answer_counts() {
        let text = "HTTP/1.1 302 Found\r\nContent-Length: 0\r\nLocation: https://b/\r\n\r\nHTTP/1.1 200 OK\r\ncontent-length: 8225329152\r\nAccept-Ranges: bytes\r\n\r\n\nhttps://b.microsoft.com/x.iso";
        assert_eq!(read_head(text), Some(("https://b.microsoft.com/x.iso".into(), 8_225_329_152)));
        assert_eq!(read_head("HTTP/1.1 200 OK\r\n\r\n\nhttps://b/"), None);
    }

    #[test]
    fn browser_download_is_detected_when_complete() {
        let root = std::env::temp_dir().join(format!("RSTest_Arrival_{}", std::process::id()));
        let downloads = root.join("downloads");
        let machine = root.join("machine");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&downloads).unwrap();
        let setup = Setup { data: root.join("data"), windows: String::new(), folders: vec![], keys: vec![], only_tests: true };
        let arrival = Arrival::new(&setup, Origin { link: String::new(), is_test: true });
        arrival.plan_normal(&machine.to_string_lossy(), Some(downloads.clone())).unwrap();
        assert_eq!(arrival.now().step, Step::Waiting);

        let part = downloads.join("Win11_24H2_English_x64.iso.crdownload");
        let iso = downloads.join("Win11_24H2_English_x64.iso");
        let mut bytes = vec![0u8; 2 << 20];
        bytes[0x8001..0x8006].copy_from_slice(b"BEA01");
        fs::write(&part, &bytes[..(1 << 20)]).unwrap();

        let mut plan = arrival.plan().unwrap();
        std::thread::scope(|scope| {
            let watcher = scope.spawn(|| arrival.wait_for_download(&mut plan));
            let since = Instant::now();
            while arrival.now().done == 0 && since.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(25));
            }
            assert_eq!(arrival.now().done, 1 << 20);
            fs::write(&iso, &bytes).unwrap();
            fs::remove_file(&part).unwrap();
            assert!(watcher.join().unwrap().unwrap());
        });
        assert_eq!(plan.image, iso);
        assert!(!plan.watches_downloads);
        let _ = fs::remove_dir_all(&root);
    }
}
