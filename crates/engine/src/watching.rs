//! Watches one app and everything it starts. Nothing is saved unless somebody asks for it.

use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering::{Relaxed, Release}},
    },
    thread::JoinHandle,
    time::Instant,
};

use residue_core::{
    activity::{Activity, Expected, Surroundings, Watch},
    events::{Event, Source, parse},
    guard::TEST_NAME,
    path,
};
use residue_platform::{
    about,
    probe::{Probes, Sleeping, ticks},
    processes::{self, Held},
    system,
    trace::{Heard, Session},
};
use serde::Serialize;
use ts_rs::TS;

use crate::{Setup, collector::Collector, fitness, plan::{Plan, Sort}, timeline::{Depth, Participant, Timeline}};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Running {
    /// The first process of the app.
    pub id: u32,
    pub name: String,
    pub path: String,
    pub processes: usize,
}

/// Running apps, each one once, however many processes it has. Parts of Windows are left out.
pub fn running(windows: &str) -> io::Result<Vec<Running>> {
    let mut apps: BTreeMap<String, Running> = BTreeMap::new();
    for process in processes::all()? {
        let Some(file) = process.path else { continue };
        if path::is_within(&file, windows) || process.id == std::process::id() {
            continue;
        }
        apps.entry(file.to_lowercase())
            .and_modify(|app| {
                app.processes += 1;
                app.id = app.id.min(process.id);
            })
            .or_insert_with(|| Running { id: process.id, name: about::description(&file).unwrap_or_else(|| process.name.trim_end_matches(".exe").to_owned()), path: file, processes: 1 });
    }
    let mut apps: Vec<Running> = apps.into_values().collect();
    apps.sort_by_key(|app| app.name.to_lowercase());
    Ok(apps)
}

fn surroundings(windows: &str, app_folder: &str, app_name: &str) -> Surroundings {
    Surroundings {
        drives: processes::drives(),
        windows: windows.to_owned(),
        #[cfg(windows)]
        profile: std::env::var("USERPROFILE").unwrap_or_default(),
        #[cfg(not(windows))]
        profile: std::env::var("HOME").unwrap_or_default(),
        person: processes::person().unwrap_or_default(),
        app_folder: app_folder.to_owned(),
        app_name: app_name.to_owned(),
    }
}

fn stem(file: &str) -> &str {
    path::name(file).rsplit_once('.').map_or(path::name(file), |(name, _)| name)
}

/// How a watch goes, for the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub steps: usize,
    pub lost: u64,
    pub is_over: bool,
    /// The disk is almost full, so nothing more is written down.
    pub is_full: bool,
    /// Memory is being read or searched, or will be in a moment.
    pub is_reading_memory: bool,
    pub processes: Vec<Participant>,
}

/// Everything about one watch that several threads need.
pub(crate) struct Watched {
    pub(crate) watch: Mutex<Watch>,
    pub(crate) plan: Plan,
    pub(crate) timeline: Arc<Timeline>,
    pub(crate) started: Instant,
    /// The same moment on the clock of the probe and of Windows.
    pub(crate) begin: u64,
    /// Events the session had already lost before.
    pub(crate) lost_before: u64,
    pub(crate) has_session: AtomicBool,
    /// Events of Windows that wait to be put in their place.
    pub(crate) heard: Mutex<Vec<Waiting>>,
    pub(crate) lost: AtomicU64,
    pub(crate) should_end: AtomicBool,
    /// Nobody takes events any more.
    pub(crate) has_ended: AtomicBool,
    /// Somebody wants to see the memory as it is now.
    pub(crate) wants_memory: AtomicBool,
    /// Some of it is being read right now.
    pub(crate) is_reading: AtomicBool,
    pub(crate) collector: Mutex<Option<JoinHandle<()>>>,
}

/// An event of Windows.
pub(crate) struct Waiting {
    pub(crate) process: u32,
    pub(crate) thread: u32,
    pub(crate) time: u64,
    pub(crate) event: Event,
}

type All = Arc<RwLock<HashMap<String, Arc<Watched>>>>;

/// What a watch needs to know about this PC.
#[derive(Clone)]
pub(crate) struct Around {
    pub(crate) data: PathBuf,
    pub(crate) windows: String,
    pub(crate) only_tests: bool,
    pub(crate) probes: Probes,
}

/// Everything that is watched right now. One session with Windows feeds all of it, and it ends with the last watch.
pub struct Watching {
    session: Mutex<Option<Session>>,
    all: All,
    around: Around,
}

fn failed(why: impl Into<String>) -> io::Error {
    io::Error::other(why.into())
}

fn poisoned<T>(_: T) -> io::Error {
    failed("Watching failed")
}

const WATCHES: &str = "watches";

impl Watching {
    /// `folder` is where the probes are.
    pub fn new(setup: &Setup, folder: &Path) -> Self {
        // Left over from a crash. The name says who made it, and a running one keeps its own.
        for entry in fs::read_dir(setup.data.join(WATCHES)).into_iter().flatten().flatten() {
            let owner = entry.file_name().to_string_lossy().split('-').next().and_then(|id| id.parse().ok());
            if owner.is_some_and(|id| Held::open(id).is_none_or(|process| process.exit().is_some())) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        Self { session: Mutex::default(), all: All::default(), around: Around { data: setup.data.clone(), windows: setup.windows.clone(), only_tests: setup.only_tests, probes: Probes::in_folder(folder) } }
    }

    /// `file` is the program of a running app. All its processes and their children are followed.
    pub fn start(&self, id: &str, file: &str) -> io::Result<()> {
        self.join(id, None, file, Plan::default())
    }

    /// The same for a recording.
    pub fn record_running(&self, id: &str, file: &str, plan: &Plan, folder: &Path) -> io::Result<()> {
        self.join(id, Some(folder), file, plan.clone())
    }

    fn join(&self, id: &str, folder: Option<&Path>, file: &str, plan: Plan) -> io::Result<()> {
        if !cfg!(any(windows, target_os = "macos")) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "Live Watch is not implemented on this platform. Administrator access will not enable it."));
        }

        let all = processes::all()?;
        let own: Vec<u32> = all.iter().filter(|process| process.path.as_deref().is_some_and(|path| path::same(path, file))).map(|process| process.id).collect();
        if own.is_empty() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "The app is not running any more"));
        }
        let around = surroundings(&self.around.windows, path::parent(file).unwrap_or_default(), stem(file));
        let family = processes::family(&own, &all);
        let may_be_blind = plan.compares;
        let mut collector = self.add(id, folder, Watch::new(around, family.iter().copied()), &all, plan)?;
        collector.may_be_blind = may_be_blind;
        for process in family.iter().filter_map(|id| all.iter().find(|process| process.id == *id)) {
            collector.join(process.id, process.parent);
        }
        self.go(id, collector)
    }

    /// Starts an app and sees everything from its first instruction on.
    pub fn launch(&self, id: &str, file: &str, words: &str) -> io::Result<()> {
        if !cfg!(windows) {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "Live Watch is not implemented on this platform. Administrator access will not enable it."));
        }

        if !Path::new(file).is_absolute() || file.starts_with(r"\\") || !Path::new(file).is_file() || !file.to_lowercase().ends_with(".exe") {
            return Err(failed("Only programs on this PC can be started"));
        }
        if self.around.only_tests && !path::name(file).starts_with(TEST_NAME) {
            return Err(failed("Test build: only RSTest_ programs can be started"));
        }
        self.begin(id, None, surroundings(&self.around.windows, path::parent(file).unwrap_or_default(), stem(file)), file, words, path::name(file), None, Plan::default())
    }

    /// Starts a file for a recording, as the plan says.
    pub fn record(&self, id: &str, file: &str, name: &str, plan: &Plan, folder: &Path) -> io::Result<()> {
        let start = plan.start_of(file, self.around.only_tests)?;
        let around = if plan.sort == Sort::Installer { surroundings(&self.around.windows, "", name) } else { surroundings(&self.around.windows, path::parent(file).unwrap_or_default(), stem(file)) };
        self.begin(id, Some(folder), around, &start.program, &start.words, &start.process, path::parent(file), plan.clone())
    }

    /// Listens first and starts the installer then, so that nothing is missed.
    pub fn install(&self, id: &str, installer: &Installer, name: &str, folder: &Path) -> io::Result<()> {
        let around = surroundings(&self.around.windows, "", name);
        self.begin(id, Some(folder), around, &installer.path, "", &installer.process, None, Plan { sort: Sort::Installer, compares: true, ..Plan::default() })
    }

    /// Starts a file inside the sandbox, whatever kind it is. `program` opens it with these words. Everything it starts is followed.
    pub fn open(&self, id: &str, file: &str, program: &str, words: &str, folder: &Path) -> io::Result<()> {
        if self.around.only_tests && !path::name(file).starts_with(TEST_NAME) {
            return Err(failed("Test build: only RSTest_ files can be started"));
        }
        let around = surroundings(&self.around.windows, path::parent(file).unwrap_or_default(), stem(file));
        self.begin(id, Some(folder), around, program, words, path::name(program), None, Plan { sort: Sort::Installer, compares: true, ..Plan::default() })
    }

    #[expect(clippy::too_many_arguments)]
    fn begin(&self, id: &str, folder: Option<&Path>, around: Surroundings, file: &str, words: &str, process: &str, place: Option<&str>, plan: Plan) -> io::Result<()> {
        // A comparison follows, so it goes on even if nothing can be seen.
        let (is_install, may_be_blind) = (plan.sort == Sort::Installer, plan.compares);
        let all = processes::all()?;
        let helpers = if is_install { all.iter().filter(|process| process.name.eq_ignore_ascii_case("msiexec.exe")).map(|process| process.id).collect() } else { vec![] };
        let expected = Expected { parent: std::process::id(), name: process.to_owned(), helpers };
        let watch = if is_install { Watch::for_install(around, expected) } else { Watch::expecting(around, expected) };
        let mut collector = self.add(id, folder, watch, &all, plan)?;
        // Windows asks about files from the internet when they are opened the usual way. That question must not get lost.
        let is_direct = file.to_lowercase().ends_with(".exe") && !system::is_from_outside(file);
        let sleeping = if is_direct {
            match Sleeping::new_in(file, words, Path::new(place.or_else(|| path::parent(file)).unwrap_or_default())) {
                Ok(sleeping) => Some(sleeping),
                // It wants administrator rights, and only the usual way asks for them.
                Err(error) if error.raw_os_error() == Some(NEEDS_ELEVATION) => None,
                Err(error) => {
                    self.forget(id);
                    return Err(error);
                }
            }
        } else {
            None
        };
        let Some(sleeping) = sleeping else {
            collector.expected = Some((process.to_lowercase(), Instant::now()));
            self.go(id, collector)?;
            return system::run(file, words).inspect_err(|_| self.forget(id));
        };
        let why = collector.adopt(sleeping.id, std::process::id(), true);
        if let Some(folder) = place.or_else(|| path::parent(file)) {
            collector.works_in(folder);
        }
        if let Some(why) = why
            && !may_be_blind
            && !collector.watched.has_session.load(Relaxed)
        {
            sleeping.end();
            self.forget(id);
            return Err(failed(fitness::refused(&why)));
        }
        collector.may_be_blind = may_be_blind;
        collector.wait_for_tasks();
        // It listens before the first instruction runs.
        if let Err(error) = self.go(id, collector) {
            sleeping.end();
            return Err(error);
        }
        sleeping.wake();
        Ok(())
    }

    fn forget(&self, id: &str) {
        if let Some(watched) = self.take(id) {
            watched.should_end.store(true, Release);
        }
    }

    /// `folder` is where its timeline stays. Without one it goes away with the watch.
    fn add(&self, id: &str, folder: Option<&Path>, mut watch: Watch, running: &[processes::Process], plan: Plan) -> io::Result<Collector> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        if self.all.read().map_err(poisoned)?.contains_key(id) {
            return Err(failed("It is watched already"));
        }
        watch.name_processes(running.iter().map(|process| (process.id, process.name.clone())));
        let timeline = match folder {
            Some(folder) => Timeline::create(folder, false)?,
            None => Timeline::create(&self.around.data.join(WATCHES).join(format!("{}-{}-{}", std::process::id(), COUNT.fetch_add(1, Relaxed), ticks())), true)?,
        };
        let mut session = self.session.lock().map_err(poisoned)?;
        let watched = Arc::new(Watched {
            watch: Mutex::new(watch),
            timeline: Arc::new(timeline),
            started: Instant::now(),
            begin: ticks(),
            lost_before: session.as_ref().map_or(0, Session::dropped),
            has_session: AtomicBool::new(session.is_some()),
            heard: Mutex::default(),
            lost: AtomicU64::new(0),
            should_end: AtomicBool::new(false),
            has_ended: AtomicBool::new(false),
            plan,
            wants_memory: AtomicBool::new(false),
            is_reading: AtomicBool::new(false),
            collector: Mutex::default(),
        });
        // In the list before the session begins, so the first events find it.
        self.all.write().map_err(poisoned)?.insert(id.to_owned(), Arc::clone(&watched));
        if cfg!(windows) && session.is_none() && system::is_administrator() {
            let all = Arc::clone(&self.all);
            match Session::start("Residue-Watch", move |heard| hear(&all, heard)) {
                Ok(new) => {
                    *session = Some(new);
                    watched.has_session.store(true, Release);
                }
                Err(error) => {
                    self.all.write().map_err(poisoned)?.remove(id);
                    return Err(error);
                }
            }
        }
        Ok(Collector::new(watched, self.around.clone()))
    }

    fn go(&self, id: &str, collector: Collector) -> io::Result<()> {
        let watched = Arc::clone(&collector.watched);
        if !cfg!(target_os = "macos") && !watched.has_session.load(Relaxed) && !collector.may_be_blind && collector.expected.is_none() && !collector.followed.iter().any(|followed| followed.probe.is_some()) {
            let why = watched.timeline.processes().into_iter().find_map(|process| if let Depth::Outside(why) = process.depth { Some(why) } else { None });
            self.forget(id);
            return Err(failed(fitness::refused(&why.unwrap_or_default())));
        }
        *watched.collector.lock().map_err(poisoned)? = Some(std::thread::Builder::new().name("collector".into()).spawn(move || collector.run())?);
        Ok(())
    }

    fn get(&self, id: &str) -> Option<Arc<Watched>> {
        self.all.read().ok()?.get(id).cloned()
    }

    /// Events that Windows had to drop during this watch.
    fn dropped(&self, watched: &Watched) -> u64 {
        self.session.lock().ok().and_then(|session| session.as_ref().map(Session::dropped)).unwrap_or(0).saturating_sub(watched.lost_before)
    }

    /// What was seen until now, and whether the app and everything it started have ended.
    pub fn so_far(&self, id: &str) -> Option<(Activity, Progress)> {
        let watched = self.get(id)?;
        let lost = self.dropped(&watched) + watched.lost.load(Relaxed);
        watched.timeline.set_lost(lost);
        let watch = watched.watch.lock().ok()?;
        let timeline = &watched.timeline;
        let seconds = watched.started.elapsed().as_secs() as u32;
        let limit = if watched.plan.seconds > 0 { watched.plan.seconds } else { u32::MAX };
        let progress = Progress { steps: timeline.len(), lost: timeline.lost(), is_over: watch.is_over() || seconds >= limit, is_full: timeline.is_full(), is_reading_memory: watched.wants_memory.load(Relaxed) || watched.is_reading.load(Relaxed) || timeline.is_searching_memory(), processes: timeline.processes() };
        Some((watch.so_far(seconds.min(limit), lost), progress))
    }

    /// Looks at the memory of everything in this watch. What it finds comes into the timeline a little later.
    pub fn look_at_memory(&self, id: &str) -> io::Result<()> {
        let watched = self.get(id).ok_or_else(|| failed("It is not watched any more"))?;
        #[cfg(target_os = "macos")]
        if !watched.timeline.processes().iter().any(|process| residue_platform::memory::Memory::open(process.id).is_some()) {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied,
                "macOS denied memory access to these processes, or they have exited. The target must permit debugging and macOS must authorize task access. Protected applications cannot be read."));
        }
        watched.wants_memory.store(true, Relaxed);
        Ok(())
    }

    pub fn timeline(&self, id: &str) -> Option<Arc<Timeline>> {
        Some(Arc::clone(&self.get(id)?.timeline))
    }

    fn take(&self, id: &str) -> Option<Arc<Watched>> {
        let (taken, is_empty) = {
            let mut all = self.all.write().ok()?;
            (all.remove(id), all.is_empty())
        };
        if is_empty {
            // Ending waits for the thread that listens, so the list must be free by now.
            let session = self.session.lock().ok()?.take();
            drop(session);
        }
        taken
    }

    /// Ends a watch. The app goes on. The timeline can still get what a comparison finds, and has to be finished then.
    pub fn stop(&self, id: &str) -> Option<(Activity, Progress, Arc<Timeline>)> {
        let watched = self.get(id)?;
        watched.should_end.store(true, Release);
        if let Some(collector) = watched.collector.lock().ok()?.take() {
            let _ = collector.join();
        }
        let (activity, progress) = self.so_far(id)?;
        self.take(id);
        Some((activity, Progress { is_over: true, ..progress }, Arc::clone(&watched.timeline)))
    }

    pub fn stop_all(&self) {
        let ids: Vec<String> = self.all.read().map(|all| all.keys().cloned().collect()).unwrap_or_default();
        ids.iter().for_each(|id| drop(self.stop(id)));
    }

    /// The probe may try again with an app that crashed.
    pub fn trust(&self, file: &str) -> io::Result<()> {
        fitness::forget(&self.around.data, file)
    }
}

const NEEDS_ELEVATION: i32 = 740 | 0x8007 << 16;

fn hear(all: &All, heard: &Heard) {
    const MOST: usize = 4_000_000;
    let Ok(all) = all.read() else { return };
    let mut event = None;
    for watched in all.values() {
        if watched.has_ended.load(Relaxed) {
            continue;
        }
        let Ok(mut watch) = watched.watch.lock() else { continue };
        // Almost all events belong to other programs. They are not looked into at all.
        if matches!(heard.source, Source::File | Source::Registry) && !watch.follows(heard.process) {
            continue;
        }
        let Some(event) = event.get_or_insert_with(|| parse(heard.source, heard.id, heard.version, heard.data)) else { return };
        let process = match event {
            &mut Event::Started { process, parent, .. } => {
                // Who belongs to the app is decided right here. The next events could already be from the new one.
                watch.see(heard.process, watched.started.elapsed().as_secs() as u32, event.clone());
                if !watch.follows(parent) && !watch.follows(process) {
                    continue;
                }
                parent
            }
            Event::Stopped { .. } => {
                watch.see(heard.process, 0, event.clone());
                continue;
            }
            Event::Traffic { process, .. } | Event::Asked { process, .. } => *process,
            // Everybody's answers help to name an address.
            Event::Resolved { .. } => {
                watch.see(heard.process, 0, event.clone());
                heard.process
            }
            Event::Task { .. } => 0,
            _ => heard.process,
        };
        if process != 0 && !watch.follows(process) {
            continue;
        }
        drop(watch);
        if let Ok(mut waiting) = watched.heard.lock() {
            if waiting.len() < MOST {
                waiting.push(Waiting { process, thread: heard.thread, time: heard.time, event: event.clone() });
            } else {
                watched.lost.fetch_add(1, Relaxed);
            }
        }
    }
}

/// A checked installer. Nothing is started by making one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installer {
    pub path: String,
    /// The program that will run: itself, or the Windows Installer.
    process: String,
}

impl Installer {
    pub(crate) fn process(&self) -> &str {
        &self.process
    }

    pub fn new(file: &str, only_tests: bool) -> io::Result<Self> {
        let refused = |why: &str| Err(io::Error::other(why.to_owned()));
        if !Path::new(file).is_absolute() || file.starts_with(r"\\") || !Path::new(file).is_file() {
            return refused("The installer does not exist");
        }
        let name = path::name(file);
        let process = match name.to_lowercase().rsplit_once('.') {
            Some((_, "exe")) => name.to_owned(),
            Some((_, "msi")) => "msiexec.exe".to_owned(),
            _ => return refused("Only .exe and .msi files can be started"),
        };
        if only_tests && !name.starts_with(residue_core::guard::TEST_NAME) {
            return refused("Test build: only RSTest_ installers can be started");
        }
        Ok(Self { path: file.to_owned(), process })
    }

    /// Started the way Explorer does it, so Windows checks and asks as always.
    pub fn run(&self) -> io::Result<()> {
        system::run(&self.path, "")
    }
}
