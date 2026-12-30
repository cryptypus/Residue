//! One thread for each watch. It reads what the probes write, lets them into new processes, and puts everything in order.

use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{Arc, Mutex, atomic::Ordering::{Acquire, Relaxed}},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use residue_core::{
    events::Event,
    guard::TEST_NAME,
    mask,
    path,
    record::Call,
    steps::{Action, Origin, Reader, Step, process_name, rename},
};
use residue_platform::{
    probe::{Probe, Refusal, ticks, ticks_per_second},
    processes::{self, Held},
    tasks::{self, Task},
};

use crate::{
    fitness,
    memory::Job,
    timeline::{Depth, New, Participant},
    watching::{Around, Waiting, Watched},
};

const PER_SECOND: u64 = 10_000_000;
/// Events of Windows come up to a second late.
const LATE: u64 = 25 * PER_SECOND / 10;
/// What a probe saw arrives at once.
const SOON: u64 = PER_SECOND / 2;
/// How far the same thing may lie apart in both sources.
const APART: u64 = 2 * PER_SECOND;

pub(crate) struct Followed {
    id: u32,
    /// Its place in the timeline.
    place: u16,
    path: String,
    held: Option<Held>,
    pub(crate) probe: Option<Probe>,
    reader: Reader,
    /// Since when it is followed.
    since: u64,
    was_probed: bool,
    began: Instant,
    is_ready: bool,
    /// What the probe saw a moment ago, so that Windows does not tell it again.
    recent: HashMap<(Action, String), u64>,
    has_ended: bool,
    /// It has just made something runnable. Its memory is looked at a little later.
    suspicion: Option<Instant>,
    /// How often that was done.
    looks: usize,
}

/// Looks at memory, each on a thread of its own, so that no probe has to wait for them.
struct Looks {
    /// The place of the process, and the question of its probe that waits for it.
    running: Vec<(usize, Option<usize>, JoinHandle<()>)>,
    waiting: VecDeque<(usize, bool)>,
    /// So many whole ones without being asked. A build tool can start thousands of programs.
    left: usize,
}

const MOST_LOOKS: usize = 60;

pub(crate) struct Collector {
    pub(crate) watched: Arc<Watched>,
    around: Around,
    pub(crate) followed: Vec<Followed>,
    /// Events of Windows that a probe may have seen too, until that is known.
    undecided: VecDeque<(u64, Waiting, Step)>,
    /// An app that is started the usual way: its name, and since when it is awaited.
    pub(crate) expected: Option<(String, Instant)>,
    /// Who used the tasks of Windows last.
    tasks: Option<(u32, u64)>,
    /// It goes on even if nothing can be seen, because a comparison follows.
    pub(crate) may_be_blind: bool,
    ticks_per_second: u64,
    /// Lost calls of processes that have ended.
    lost: u64,
    handed: Handed,
    looks: Looks,
    #[cfg(target_os = "macos")]
    descriptors: std::collections::HashSet<residue_platform::observe::Descriptor>,
}

/// Programs that a part of Windows starts for the app. They are not its children, and would be missed otherwise.
#[derive(Default)]
struct Handed {
    /// The program in lower case, who asked for it, and what starts it.
    programs: Vec<(String, u32, String)>,
    /// Tasks from before the watch. Listing them takes a moment, and the app may be faster.
    before: Option<JoinHandle<Vec<Task>>>,
    known: Vec<Task>,
    /// Who asked for the tasks of Windows, and until when new ones are looked for.
    tasks: Option<(u32, Instant)>,
    looked: Option<Instant>,
}

impl Handed {
    fn expect(&mut self, line: &str, by: u32, via: String) {
        let Some(program) = program_of(line) else { return };
        if !self.programs.iter().any(|(known, ..)| *known == program) {
            self.programs.push((program, by, via));
        }
    }

    fn wait(&mut self) {
        if let Some(before) = self.before.take() {
            self.known = before.join().unwrap_or_default();
        }
    }

    fn watch_tasks(&mut self, by: u32) {
        const PATIENCE: Duration = Duration::from_secs(60);
        self.tasks = Some((by, Instant::now() + PATIENCE));
    }

    fn look_at_tasks(&mut self) {
        let Some((by, until)) = self.tasks else { return };
        self.wait();
        for task in tasks::all().unwrap_or_default() {
            if self.known.contains(&task) {
                continue;
            }
            for program in task.programs() {
                self.expect(&program, by, format!("task {}", task.path.trim_start_matches('\\')));
            }
            self.known.push(task);
        }
        if until < Instant::now() {
            self.tasks = None;
        }
    }
}

/// The program that a command line starts, in lower case. None for parts of Windows, because those are not followed.
fn program_of(line: &str) -> Option<String> {
    let line = residue_platform::registry::fill_in(line).to_lowercase();
    let line = line.trim().trim_start_matches(r"\??\");
    let program = match line.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => line.find(".exe").map_or(line, |end| &line[..end + 4]),
    };
    let windows = std::env::var("SystemRoot").unwrap_or_default();
    (program.contains('\\') && !path::is_within(program, &windows)).then(|| program.to_owned())
}

impl Collector {
    pub(crate) fn new(watched: Arc<Watched>, around: Around) -> Self {
        Self { #[cfg(target_os = "macos")] descriptors: Default::default(), watched, around, followed: Vec::new(), undecided: VecDeque::new(), expected: None, tasks: None, may_be_blind: false, ticks_per_second: ticks_per_second(), lost: 0, handed: Handed { before: std::thread::Builder::new().name("tasks".into()).spawn(|| tasks::all().unwrap_or_default()).ok(), ..Handed::default() }, looks: Looks { running: vec![], waiting: VecDeque::new(), left: MOST_LOOKS } }
    }

    /// An app that is not running yet can wait until it is known what was there before it.
    pub(crate) fn wait_for_tasks(&mut self) {
        self.handed.wait();
    }

    /// 100 ns since the start of the watch.
    fn time(&self, ticks: u64) -> u64 {
        (u128::from(ticks.saturating_sub(self.watched.begin)) * u128::from(PER_SECOND) / u128::from(self.ticks_per_second)) as u64
    }

    fn has_session(&self) -> bool {
        self.watched.has_session.load(Relaxed)
    }

    /// Joins a process that runs already.
    pub(crate) fn join(&mut self, id: u32, parent: u32) {
        self.adopt(id, parent, false);
        #[cfg(target_os = "macos")]
        self.process_observation(self.followed.len() - 1, Action::OpenedProcess, "Monitoring attached; process was already running");
    }

    /// Follows one more process. Returns why the probe is not in it.
    pub(crate) fn adopt(&mut self, id: u32, parent: u32, is_new: bool) -> Option<String> {
        // Windows may give the number of an ended process to a new one.
        self.followed.iter_mut().filter(|followed| followed.id == id).for_each(|followed| followed.has_ended = true);
        let held = Held::open(id);
        let path = processes::path_of(id).unwrap_or_default();
        let name = path::name(&path).to_owned();
        let left_out = cfg!(target_os = "macos").then(|| "Sampled processes, open files and sockets; operations between samples and system calls are not captured".to_owned()).or_else(|| (!self.watched.plan.probe).then(|| "Only watched from outside".to_owned()));
        let probe = match left_out.or_else(|| fitness::why_not(&path, &self.around.data, self.around.only_tests)) {
            Some(why) => Err(why),
            None => if is_new { Probe::before_start(id, &self.around.probes) } else { Probe::join(id, &self.around.probes) }.map_err(|refusal| (if refusal == Refusal::HasEnded && held.is_some() { fitness::reason(Refusal::NeedsRights) } else { fitness::reason(refusal) }).to_owned()),
        };
        let (probe, why) = match probe {
            Ok(probe) => (Some(probe), None),
            Err(why) => (None, Some(why)),
        };
        let depth = match &why {
            Some(why) => Depth::Outside(why.clone()),
            None if is_new => Depth::Whole,
            None => Depth::Joined,
        };
        let place = self.watched.timeline.join(Participant { id, parent, name: name.clone(), path: path.clone(), depth, unwatched: vec![], exit: None, via: None }).unwrap_or(u16::MAX);
        if let Ok(mut watch) = self.watched.watch.lock() {
            watch.follow(id, &name);
        }
        let reader = Reader::new(id, probe.as_ref().is_some_and(Probe::is_32)).with_starter(starter);
        self.followed.push(Followed { id, place, path, held, was_probed: probe.is_some(), probe, reader, since: self.time(ticks()), began: Instant::now(), is_ready: false, recent: HashMap::new(), has_ended: false, suspicion: None, looks: 0 });
        why
    }

    /// Where the program that was let in last works.
    pub(crate) fn works_in(&mut self, folder: &str) {
        if let Some(followed) = self.followed.last_mut() {
            followed.reader.set_folder(folder);
        }
    }

    /// Only listens to what Windows says about it, such as the service that installs .msi files.
    fn observe(&mut self, id: u32) {
        let path = processes::path_of(id).unwrap_or_default();
        let about = Participant { id, parent: 0, name: path::name(&path).to_owned(), path: path.clone(), depth: Depth::Outside("Part of Windows".into()), unwatched: vec![], exit: None, via: None };
        let place = self.watched.timeline.join(about).unwrap_or(u16::MAX);
        self.followed.push(Followed { id, place, path, held: Held::open(id), probe: None, was_probed: false, reader: Reader::new(id, false), since: self.time(ticks()), began: Instant::now(), is_ready: false, recent: HashMap::new(), has_ended: false, suspicion: None, looks: 0 });
    }

    pub(crate) fn run(mut self) {
        let mut saved = Instant::now();
        let mut ending = None;
        #[cfg(target_os = "macos")]
        let mut sampled = Instant::now() - Duration::from_secs(1);
        #[cfg(target_os = "macos")]
        let mut descriptors_at = Instant::now() - Duration::from_secs(2);
        loop {
            #[cfg(target_os = "macos")]
            if sampled.elapsed() >= Duration::from_millis(250) {
                self.sample_processes();
                sampled = Instant::now();
            }
            #[cfg(target_os = "macos")]
            if descriptors_at.elapsed() >= Duration::from_secs(1) && !self.watched.should_end.load(Acquire) {
                self.sample_descriptors();
                descriptors_at = Instant::now();
            }
            let mut taken = 0;
            for index in 0..self.followed.len() {
                self.let_in_children(index);
                taken += self.read(index);
            }
            self.expect();
            self.look_for_handed();
            self.listen(ending.is_some());
            for index in 0..self.followed.len() {
                if !cfg!(target_os = "macos") { self.check(index); }
            }
            self.look_at_memory();
            let hold = if self.has_session() { LATE } else { SOON };
            if saved.elapsed() > Duration::from_millis(200) {
                saved = Instant::now();
                self.count_lost();
                let _ = self.watched.timeline.save(self.time(ticks()).saturating_sub(hold));
            }
            if self.watched.plan.seconds > 0 && self.watched.started.elapsed().as_secs() >= self.watched.plan.seconds.into() {
                self.watched.should_end.store(true, Relaxed);
            }
            if self.watched.should_end.load(Acquire) {
                if ending.is_none() {
                    self.look_a_last_time();
                }
                let since = *ending.get_or_insert_with(|| {
                    self.followed.iter().filter_map(|followed| followed.probe.as_ref()).for_each(Probe::end);
                    Instant::now()
                });
                // The last events of Windows are still on their way. The rings are read to their end.
                let patience = if self.has_session() { Duration::from_millis(1500) } else { Duration::ZERO };
                if since.elapsed() >= patience && taken == 0 && self.looks.running.is_empty() && self.looks.waiting.is_empty() {
                    break;
                }
            }
            if taken == 0 {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
        self.listen(true);
        self.decide(u64::MAX);
        self.count_lost();
        self.watched.has_ended.store(true, Relaxed);
        let _ = self.watched.timeline.save(u64::MAX);
    }

    /// Snapshot observations are deliberately labelled as such, never as intercepted calls.
    #[cfg(target_os = "macos")]
    fn sample_processes(&mut self) {
        let Ok(all) = processes::all() else { return };
        let roots: Vec<_> = self.followed.iter().filter(|p| !p.has_ended).map(|p| p.id).collect();
        let family = processes::family(&roots, &all);
        for process in all.iter().filter(|p| family.contains(&p.id)) {
            if self.followed.iter().any(|p| p.id == process.id && !p.has_ended) { continue; }
            self.adopt(process.id, process.parent, false);
            let index = self.followed.len() - 1;
            self.process_observation(index, Action::StartedProcess, "First observed in a process snapshot; exact start time is unknown");
        }
        for index in 0..self.followed.len() {
            if self.followed[index].has_ended || all.iter().any(|p| p.id == self.followed[index].id) { continue; }
            self.process_observation(index, Action::Ended, "No longer present in the process snapshot; exit status is unknown");
            self.followed[index].has_ended = true;
            let id = self.followed[index].id;
            if let Ok(mut watch) = self.watched.watch.lock() {
                watch.see(id, self.watched.started.elapsed().as_secs() as u32, Event::Stopped { process: id });
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn process_observation(&self, index: usize, action: Action, note: &str) {
        let step = Step { note: note.into(), ..Step::new(action, &self.followed[index].path) };
        self.snapshot_step(index, step);
    }

    #[cfg(target_os = "macos")]
    fn snapshot_step(&self, index: usize, step: Step) {
        let followed = &self.followed[index];
        let time = self.time(ticks());
        if let Ok(mut watch) = self.watched.watch.lock() {
            if self.watched.plan.counts(&step) { watch.add(followed.id, (time / PER_SECOND) as u32, &step); }
        }
        if self.watched.plan.keeps(&step) {
            let _ = self.watched.timeline.write(|add| add(New { time, process: followed.place, thread: 0, origin: Origin::Snapshot, step, call: None }));
        }
    }

    #[cfg(target_os = "macos")]
    fn sample_descriptors(&mut self) {
        let ids: Vec<_> = self.followed.iter().filter(|p| !p.has_ended).map(|p| p.id).collect();
        // Bound each sampling pass to one lsof invocation so Stop remains responsive.
        if ids.len() > 256 {
            self.coverage_gap("Open-file/socket sampling paused: more than 256 processes are being followed");
            return;
        }
        match residue_platform::observe::snapshot(&ids) {
            Ok(current) => {
                for descriptor in current.difference(&self.descriptors) {
                    if let Some(index) = self.followed.iter().position(|p| p.id == descriptor.pid && !p.has_ended) {
                        if let Some(step) = descriptor.observation() { self.snapshot_step(index, step); }
                    }
                }
                self.descriptors = current;
            }
            Err(error) => self.coverage_gap(&format!("Open-file/socket snapshot failed: {error}")),
        }
    }

    #[cfg(target_os = "macos")]
    fn coverage_gap(&self, message: &str) {
        for followed in self.followed.iter().filter(|p| !p.has_ended) {
            self.watched.timeline.change(followed.place, |process| {
                if !process.unwatched.iter().any(|gap| gap == message) { process.unwatched.push(message.into()); }
            });
        }
    }

    fn count_lost(&self) {
        let lost = self.lost + self.followed.iter().filter_map(|followed| followed.probe.as_ref()).map(Probe::lost).sum::<u64>();
        self.watched.lost.store(lost, Relaxed);
    }

    fn let_in_children(&mut self, index: usize) {
        let followed = &self.followed[index];
        let Some(probe) = followed.probe.as_ref().filter(|_| !followed.has_ended) else { return };
        probe.beat();
        let parent = followed.id;
        for (ask, child) in probe.asks() {
            if child == parent {
                if !self.looks.running.iter().any(|(place, of, _)| *place == index && *of == Some(ask)) {
                    self.look(index, true, Some(ask));
                }
                continue;
            }
            // Every other app goes on waiting for us in the meantime.
            self.followed.iter().filter_map(|followed| followed.probe.as_ref()).for_each(Probe::beat);
            if !self.watched.should_end.load(Relaxed) {
                self.adopt(child, parent, true);
            }
            if let Some(probe) = &self.followed[index].probe {
                probe.answer(ask, child);
            }
        }
    }

    fn answer(&self, index: usize, ask: Option<usize>) {
        if let Some((followed, ask)) = self.followed.get(index).filter(|followed| !followed.has_ended).zip(ask)
            && let Some(probe) = &followed.probe
        {
            probe.answer(ask, followed.id);
        }
    }

    /// Starts one more look at the memory of a process. `ask` is answered as soon as it is over.
    fn look(&mut self, index: usize, is_whole: bool, ask: Option<usize>) {
        const AT_ONCE: usize = 4;
        if !self.watched.plan.memory {
            return self.answer(index, ask);
        }
        let around = self.watched.watch.lock().map(|watch| watch.around().clone());
        let is_enough = is_whole && ask.is_some() && self.looks.left == 0;
        let followed = &mut self.followed[index];
        // Where the probe may not go, nobody looks.
        let (Ok(around), false) = (around, is_enough || followed.has_ended || self.around.only_tests && !path::name(&followed.path).starts_with(TEST_NAME)) else { return self.answer(index, ask) };
        if !cfg!(target_os = "macos") && followed.probe.is_none() { return self.answer(index, ask); }
        if self.looks.running.len() >= AT_ONCE {
            // A probe asks again.
            if ask.is_none() && !self.looks.waiting.contains(&(index, is_whole)) {
                self.looks.waiting.push_back((index, is_whole));
            }
            return;
        }
        if is_whole {
            self.looks.left = self.looks.left.saturating_sub(1);
        }
        let id = followed.id;
        let job = Job { id, place: followed.place, label: format!("{} {id}", path::name(&followed.path)), program: followed.path.clone(), rooms: followed.probe.as_ref().map(Probe::rooms).unwrap_or_default(), is_whole, around, begun: self.watched.started };
        followed.looks += 1;
        followed.suspicion = None;
        let timeline = Arc::clone(&self.watched.timeline);
        match std::thread::Builder::new().name("memory".into()).spawn(move || timeline.take_memory(&job)) {
            Ok(thread) => self.looks.running.push((index, ask, thread)),
            Err(_) => self.answer(index, ask),
        }
    }

    fn look_at_memory(&mut self) {
        /// It takes a moment until something is unpacked.
        const PAUSE: Duration = Duration::from_millis(1500);
        /// What makes code all the time is looked at once more in the end.
        const MOST: usize = 5;
        let over: Vec<_> = self.looks.running.extract_if(.., |(.., thread)| thread.is_finished()).collect();
        for (index, ask, thread) in over {
            let _ = thread.join();
            self.answer(index, ask);
        }
        for (index, is_whole) in std::mem::take(&mut self.looks.waiting) {
            self.look(index, is_whole, None);
        }
        let is_wanted = self.watched.wants_memory.load(Relaxed);
        for index in 0..self.followed.len() {
            let followed = &self.followed[index];
            let is_due = followed.looks < MOST && followed.suspicion.is_some_and(|since| since.elapsed() > PAUSE * (followed.looks as u32 + 1));
            if (is_wanted || is_due) && !followed.has_ended {
                self.look(index, is_wanted, None);
            }
        }
        // In this order, so that it never seems to be done in between.
        self.watched.is_reading.store(!self.looks.running.is_empty() || !self.looks.waiting.is_empty(), Relaxed);
        if is_wanted {
            self.watched.wants_memory.store(false, Relaxed);
        }
    }

    /// What was started for the watch is looked at in the end, even if it goes on. Apps that ran before are only looked at when somebody wants it.
    fn look_a_last_time(&mut self) {
        let is_whole: Vec<bool> = self.watched.timeline.processes().iter().map(|process| process.depth == Depth::Whole).collect();
        for index in 0..self.followed.len() {
            let followed = &self.followed[index];
            if !followed.has_ended && self.looks.left > 0 && is_whole.get(usize::from(followed.place)).copied().unwrap_or(false) {
                self.look(index, true, None);
            }
        }
    }

    fn read(&mut self, index: usize) -> usize {
        const AT_ONCE: usize = 2 << 20;
        /// A call that took longer is told when it was over, because others came in between.
        const LONG: u64 = SOON * 8 / 10;
        let (begin, per_second, has_session) = (self.watched.begin, self.ticks_per_second, self.has_session());
        let since_begin = |ticks: u64| (u128::from(ticks.saturating_sub(begin)) * u128::from(PER_SECOND) / u128::from(per_second)) as u64;
        let known: Vec<(u32, String)> = self.followed.iter().map(|followed| (followed.id, path::name(&followed.path).to_owned())).collect();
        let is_32 = self.followed[index].probe.as_ref().is_some_and(Probe::is_32);
        let Followed { id, place, probe: Some(probe), reader, recent, suspicion, has_ended: false, .. } = &mut self.followed[index] else { return 0 };
        let Ok(mut watch) = self.watched.watch.lock() else { return 0 };
        let around = watch.around().clone();
        let (mut taken, mut tasks, mut handed) = (0, None, vec![]);
        let _ = self.watched.timeline.write(|add| {
            taken = probe.read(AT_ONCE, |call: &Call| {
                let (start, end) = (since_begin(call.start), since_begin(call.end));
                let time = if call.end != 0 && end.saturating_sub(start) > LONG { end } else { start };
                reader.read(call, |mut step| {
                    // Windows counts what goes over the network better, because it also knows how much came in later.
                    if has_session && matches!(step.action, Action::Sent | Action::Received) {
                        return;
                    }
                    if step.action == Action::MadeRunnable {
                        suspicion.get_or_insert_with(Instant::now);
                    }
                    rename(&mut step, &around, is_32);
                    name_process(&mut step, &known);
                    if step.action == Action::UsedTasks {
                        tasks = Some(time);
                    }
                    let is_task_tool = || step.action == Action::StartedProcess && path::name(&step.target).eq_ignore_ascii_case("schtasks.exe");
                    if step.is_ok && (step.action == Action::SetValue && starts_something(&step.target) || matches!(step.action, Action::CreatedService | Action::ChangedService | Action::StartedService | Action::UsedTasks) || is_task_tool()) {
                        handed.push(step.clone());
                    }
                    if has_session && step.is_ok {
                        recent.insert((step.action, step.target.to_lowercase()), time);
                    }
                    if self.watched.plan.counts(&step) {
                        watch.add(*id, (time / PER_SECOND) as u32, &step);
                    }
                    if self.watched.plan.keeps(&step) {
                        add(New { time, process: *place, thread: call.thread, origin: Origin::App, step, call: Some(call) });
                    }
                });
            });
        });
        if let Some(time) = tasks {
            self.tasks = Some((*id, time));
        }
        let id = *id;
        drop(watch);
        for step in handed {
            match step.action {
                Action::StartedService => {
                    let command = residue_platform::registry::text(&format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{}", step.target), "ImagePath");
                    self.handed.expect(&command.unwrap_or_default(), id, format!("service {}", step.target));
                }
                // What it was set to is not in the call, because it could be anything. Here it is what will be started.
                Action::SetValue => {
                    let value = if step.note == residue_core::steps::DEFAULT { "" } else { &step.note };
                    if let Some(data) = residue_platform::registry::shown(&step.target, value) {
                        self.watched.timeline.tell(&step.target, &step.note, mask::line(&data));
                    }
                }
                Action::CreatedService | Action::ChangedService => self.handed.expect(&step.note, id, format!("service {}", step.target)),
                _ => self.handed.watch_tasks(id),
            }
        }
        taken
    }

    /// Programs that services and tasks have started for the app.
    fn look_for_handed(&mut self) {
        const PAUSE: Duration = Duration::from_millis(250);
        if self.handed.tasks.is_none() && self.handed.programs.is_empty() || self.handed.looked.is_some_and(|last| last.elapsed() < PAUSE) {
            return;
        }
        self.handed.looked = Some(Instant::now());
        self.handed.look_at_tasks();
        let names: Vec<String> = self.handed.programs.iter().map(|(program, ..)| path::name(program).to_owned()).collect();
        if names.is_empty() {
            return;
        }
        for process in processes::named(&names).unwrap_or_default() {
            let is_known = self.followed.iter().any(|followed| followed.id == process.id && !followed.has_ended);
            // Its own children wait for us and are let in on their own.
            let is_child = self.followed.iter().any(|followed| followed.id == process.parent);
            let Some(file) = process.path.filter(|_| !is_known && !is_child) else { continue };
            let Some((_, by, via)) = self.handed.programs.iter().find(|(program, ..)| path::same(program, &file)).cloned() else { continue };
            self.adopt(process.id, by, false);
            if let Some(followed) = self.followed.last() {
                self.watched.timeline.change(followed.place, |process| process.via = Some(via));
            }
        }
    }

    /// An app that was started the usual way shows up as a child of ours.
    fn expect(&mut self) {
        const PATIENCE: Duration = Duration::from_secs(120);
        let Some((name, since)) = &self.expected else { return };
        if since.elapsed() > PATIENCE {
            self.expected = None;
            return;
        }
        // Rarely enough to cost nothing, often enough to miss little.
        std::thread::sleep(Duration::from_millis(20));
        let known: Vec<u32> = self.followed.iter().map(|followed| followed.id).collect();
        let Some(child) = processes::children(std::process::id()).ok().and_then(|all| all.into_iter().find(|child| child.name.eq_ignore_ascii_case(name) && !known.contains(&child.id))) else { return };
        self.expected = None;
        self.adopt(child.id, child.parent, false);
    }

    /// Takes over what Windows has told since the last time.
    fn listen(&mut self, is_ending: bool) {
        let heard = self.watched.heard.lock().map(|mut heard| std::mem::take(&mut *heard)).unwrap_or_default();
        for waiting in heard {
            let time = self.time(waiting.time);
            let step = if let Event::Started { process, parent, image } = &waiting.event {
                // The one that a probe has asked about is known, even if it has ended by now.
                let is_known = self.followed.iter().any(|followed| followed.id == *process && followed.since >= time);
                let is_own = self.watched.watch.lock().is_ok_and(|watch| watch.is_own(*process));
                if !is_known && !is_ending && is_own {
                    self.adopt(*process, *parent, false);
                }
                let mut step = Step { amount: u64::from(*process), ..Step::new(Action::StartedProcess, image) };
                if let Ok(watch) = self.watched.watch.lock() {
                    rename(&mut step, watch.around(), false);
                }
                Some(step)
            } else {
                self.watched.watch.lock().ok().and_then(|mut watch| watch.step(waiting.event.clone()))
            };
            let Some(step) = step else { continue };
            if waiting.process != 0 && !self.followed.iter().any(|followed| followed.id == waiting.process) {
                self.observe(waiting.process);
            }
            self.undecided.push_back((time, waiting, step));
        }
        let now = self.time(ticks());
        self.decide(now.saturating_sub(LATE - PER_SECOND));
        if self.has_session() {
            for followed in self.followed.iter_mut().filter(|followed| followed.recent.len() > 50_000) {
                followed.recent.retain(|_, time| *time + 6 * PER_SECOND > now);
            }
        }
    }

    /// Keeps what no probe has told, up to that moment.
    fn decide(&mut self, until: u64) {
        if self.undecided.front().is_none_or(|(time, ..)| *time >= until) {
            return;
        }
        let watched = Arc::clone(&self.watched);
        let Ok(mut watch) = watched.watch.lock() else { return };
        let _ = watched.timeline.write(|add| {
            while let Some((time, mut waiting, mut step)) = self.undecided.pop_front_if(|(time, ..)| *time < until) {
                if waiting.process == 0 {
                    // The service of Windows made the task. Whoever has just asked it for something is meant.
                    let Some((process, _)) = self.tasks.filter(|(_, asked)| asked.abs_diff(time) < 30 * PER_SECOND) else { continue };
                    waiting.process = process;
                }
                let Some(followed) = self.followed.iter().rev().find(|followed| followed.id == waiting.process) else { continue };
                let is_told = followed.was_probed && time >= followed.since && followed.recent.get(&(step.action, step.target.to_lowercase())).is_some_and(|told| told.abs_diff(time) < APART);
                // What the app opened again and again is told by the probe under the name it used.
                let is_unnamed = followed.was_probed && step.target == residue_core::steps::EARLIER;
                if is_told || is_unnamed {
                    continue;
                }
                if step.action == Action::UsedTasks {
                    self.tasks = Some((waiting.process, time));
                }
                step.is_ok = true;
                if watched.plan.counts(&step) {
                    watch.add(waiting.process, (time / PER_SECOND) as u32, &step);
                }
                if watched.plan.keeps(&step) {
                    add(New { time, process: followed.place, thread: waiting.thread, origin: Origin::Windows, step, call: None });
                }
            }
        });
    }

    /// Whether a process has ended, and whether its probe works.
    fn check(&mut self, index: usize) {
        const PATIENCE: Duration = Duration::from_secs(10);
        let now = self.time(ticks());
        let followed = &mut self.followed[index];
        if followed.has_ended {
            return;
        }
        let exit = match &followed.probe {
            Some(probe) => probe.exit(),
            None => followed.held.as_ref().and_then(Held::exit),
        };
        if let Some(probe) = &followed.probe {
            if !followed.is_ready && probe.is_ready() {
                followed.is_ready = true;
            }
            let is_shut_out = probe.is_refused() || !followed.is_ready && exit.is_none() && followed.began.elapsed() > PATIENCE;
            if is_shut_out {
                self.watched.timeline.change(followed.place, |process| process.depth = Depth::Outside(fitness::reason(Refusal::IsClosed).into()));
                followed.probe = None;
                followed.was_probed = false;
                return;
            }
        }
        let Some(code) = exit else { return };
        // The ring may have got its last lines right before the end.
        if self.read(index) > 0 {
            return;
        }
        let followed = &mut self.followed[index];
        followed.has_ended = true;
        // Its memory goes now. A build tool can start thousands of programs.
        let probe = followed.probe.take();
        self.lost += probe.as_ref().map_or(0, Probe::lost);
        let timeline = &self.watched.timeline;
        let unwatched = probe.as_ref().map(|probe| probe.unwatched().into_iter().map(str::to_owned).collect()).unwrap_or_default();
        timeline.change(followed.place, |process| {
            process.exit = Some(code);
            process.unwatched = unwatched;
        });
        if fitness::is_crash(code) {
            if probe.is_some() {
                fitness::remember(&self.around.data, &followed.path);
            }
            let step = Step { note: format!("{code:#x}"), is_ok: false, ..Step::new(Action::Ended, "") };
            let _ = timeline.write(|add| add(New { time: now, process: followed.place, thread: 0, origin: Origin::App, step, call: None }));
        }
        let id = followed.id;
        if let Ok(mut watch) = self.watched.watch.lock() {
            watch.see(id, 0, Event::Stopped { process: id });
        }
    }
}

/// Keys that say what runs, or how Windows protects itself.
fn starts_something(key: &str) -> bool {
    const PLACES: [&str; 14] = [r"\currentversion\run", r"\currentversion\winlogon", r"\currentversion\windows", r"\image file execution options\", r"\silentprocessexit\", r"\active setup\", r"\currentcontrolset\services\", r"\classes\clsid\", r"_classes\clsid\", r"\shell\", r"\policies\", r"\windows defender", r"\session manager", r"\currentversion\uninstall\"];
    let key = key.to_lowercase();
    PLACES.iter().any(|place| key.contains(place))
}

/// `#77` becomes `app.exe 77` when it is one of the followed.
fn name_process(step: &mut Step, known: &[(u32, String)]) {
    if let Some(id) = step.target.strip_prefix('#').and_then(|id| id.parse::<u32>().ok())
        && let Some((_, name)) = known.iter().rev().find(|(known, _)| *known == id)
    {
        step.target = format!("{name} {}", process_name(id).trim_start_matches('#'));
    }
}

/// The part of kernelbase.dll that CreateProcess is made of. The same file is in every process.
fn starter(library: &str) -> Option<(u32, u32)> {
    static KNOWN: Mutex<BTreeMap<String, Option<(u32, u32)>>> = Mutex::new(BTreeMap::new());
    *KNOWN.lock().ok()?.entry(library.to_lowercase()).or_insert_with(|| {
        let functions = residue_analyze::functions_of(library);
        let from = functions.iter().find(|(_, name)| *name == "CreateProcessInternalW").map(|(place, _)| *place)?;
        Some((from, *functions.range(from + 1..).next()?.0))
    })
}
