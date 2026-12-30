#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! The window and its commands. The work itself is in residue-engine and residue-analyze.

mod console;
mod files;
mod past;
mod results;
mod sandbox;

use std::{io, path::{Path, PathBuf}, sync::{Arc, Condvar, Mutex, atomic::{AtomicUsize, Ordering}}};

use base64::Engine;
use residue_core::activity::Activity;
use residue_engine::{
    ONLY_TESTS, Setup,
    apps::{self, Installed},
    lists::{self, Kept, Overview},
    menu,
    places::{self, Location},
    recording::{Item, Recording, Recordings},
    removal::{Removals, Summary},
    rulebook::Rulebook,
    timeline::{Depth, Timeline},
    plan::{self, Plan, Sort},
    watching::{self, Progress, Running, Watching},
};
use residue_platform::{PROGRESS, about::description, icon as icons, signature::{self, Signature}, system};
use residue_rules::Entry;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent, menu::{MenuBuilder, MenuItemBuilder}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}};
use tauri_plugin_dialog::DialogExt;

use residue_sandbox::{arrival::{Arrival, Step}, machine::Machines};
use results::Results;
use sandbox::Runs;

type Answer<T> = Result<T, String>;

#[derive(serde::Serialize)]
struct Waiting {
    path: String,
    /// "analyze", "watch", "install" or "sandbox"
    what: &'static str,
}

struct App {
    setup: Setup,
    /// Recording, removing and restoring happen one at a time. Everything that only reads runs next to them.
    busy: Mutex<()>,
    analyses: (Mutex<usize>, Condvar),
    watching: Watching,
    results: Results,
    /// Files from the right-click menu that wait for the window.
    waiting: Mutex<Vec<Waiting>>,
    rules: Rulebook,
    machines: Machines,
    arrival: Arrival,
    runs: Runs,
    test_data: Option<PathBuf>,
}

static POP_COUNT: AtomicUsize = AtomicUsize::new(1);

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

const WINDOW_BG: tauri::window::Color = tauri::window::Color(0x27, 0x28, 0x2b, 0xff);

fn pop_position(x: Option<i32>, y: Option<i32>) -> Option<(f64, f64)> {
    let (px, py) = (x?, y?);
    if !(-16_000..=32_000).contains(&px) || !(-16_000..=32_000).contains(&py) {
        return None;
    }
    Some((f64::from(px - 160), f64::from(py - 24)))
}

/// Must be `async` so `WebviewWindowBuilder::build` runs off the WebView2 UI thread (avoids the Windows wry#583 deadlock).
#[tauri::command]
async fn pop_out(app: AppHandle, spec: String, title: String, x: Option<i32>, y: Option<i32>) -> Answer<()> {
    let number = POP_COUNT.fetch_add(1, Ordering::Relaxed);
    let label = format!("pop-{number}");
    let url = format!("index.html?pop={}", percent_encode(&spec));
    let clean_title: String = title.chars().filter(|ch| !ch.is_control()).take(80).collect();
    let test_data = app.state::<App>().test_data.clone();
    let position = pop_position(x, y);
    let built_label = label.clone();
    let built_title = clean_title.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut window = WebviewWindowBuilder::new(&app, &built_label, WebviewUrl::App(url.into()))
            .title(if built_title.is_empty() { "Residue".into() } else { format!("{built_title} - Residue") })
            .background_color(WINDOW_BG)
            .decorations(false).shadow(true).inner_size(1080.0, 720.0).min_inner_size(640.0, 420.0);
        if let Some((wx, wy)) = position {
            window = window.position(wx, wy);
        } else {
            window = window.center();
        }
        if let Some(folder) = test_data {
            window = window.data_directory(folder);
        }
        window.build().map_err(|error| error.to_string())?;
        Ok::<(), String>(())
    })
    .await
    .map_err(|error| error.to_string())??;
    console::log("ok", "WIN", "Opened tab in new window", Some(&format!("label={label} title={clean_title}")));
    Ok(())
}

#[tauri::command]
fn console_is_on() -> Answer<bool> {
    Ok(console::is_on())
}

#[tauri::command]
fn set_console(on: bool) -> Answer<bool> {
    console::set_on(on).map_err(|error| error.to_string())
}

#[tauri::command]
fn console_log(level: String, scope: String, message: String, detail: Option<String>) {
    console::log(&level, &scope, &message, detail.as_deref());
}

/// `--analyze <file>` from the right-click menu, or the others after a restart as administrator. Anything else is ignored.
fn asked_for(words: &[String]) -> Option<Waiting> {
    [("--analyze", "analyze"), ("--watch", "watch"), ("--install", "install"), ("--sandbox", "sandbox")].into_iter().find_map(|(option, what)| {
        let at = words.iter().position(|word| word == option)?;
        Some(Waiting { path: words.get(at + 1).filter(|file| Path::new(file).is_absolute()).cloned()?, what })
    })
}

/// Work that only reads, away from the window's thread.
async fn aside<T: Send + 'static>(app: AppHandle, job: impl FnOnce(&App) -> io::Result<T> + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(move || job(&app.state::<App>())).await.map_err(|error| error.to_string())?.map_err(|error| error.to_string())
}

/// Work that changes something, or needs the PC to hold still.
async fn alone<T: Send + 'static>(app: AppHandle, job: impl FnOnce(&App) -> io::Result<T> + Send + 'static) -> Answer<T> {
    aside(app, move |app| {
        let _one_at_a_time = app.busy.try_lock().map_err(|_| io::Error::other("Still busy with something else"))?;
        job(app)
    })
    .await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct About {
    version: &'static str,
    is_administrator: bool,
    supports_live_watch: bool,
    sampled_watch: bool,
    only_tests: bool,
}

#[tauri::command]
fn about() -> About {
    About { sampled_watch: cfg!(target_os = "macos"), supports_live_watch: cfg!(any(windows, target_os = "macos")), version: env!("CARGO_PKG_VERSION"), is_administrator: system::is_administrator(), only_tests: ONLY_TESTS }
}

#[tauri::command]
fn progress() -> usize {
    PROGRESS.load(Ordering::Relaxed)
}

// ---- recordings

#[tauri::command]
async fn recordings(app: AppHandle) -> Answer<Vec<Recording>> {
    aside(app, |app| Recordings::new(&app.setup).list()).await
}

#[tauri::command]
async fn start(app: AppHandle, name: String) -> Answer<Recording> {
    alone(app, move |app| Recordings::new(&app.setup).start(&name)).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Chosen {
    name: String,
    signature: &'static str,
    signer: Option<String>,
    sort: Sort,
}

/// What a program or script says about itself, before anybody starts it.
#[tauri::command]
async fn program(app: AppHandle, path: String) -> Answer<Chosen> {
    aside(app, move |_| {
        let sort = plan::guess(&path);
        Plan { sort, ..Plan::default() }.check(&path, ONLY_TESTS)?;
        let (signature, signer) = signed(&path);
        let stem = Path::new(&path).file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Chosen { name: description(&path).unwrap_or(stem), signature, signer, sort })
    })
    .await
}

/// Records as the plan says, and starts the file or joins it if it runs already. Only a click gets here.
#[tauri::command]
async fn record(app: AppHandle, path: String, name: String, plan: Plan, is_running: bool) -> Answer<Recording> {
    alone(app, move |app| {
        if !is_running {
            plan.check(&path, ONLY_TESTS)?;
        }
        let recordings = Recordings::new(&app.setup);
        let recording = recordings.start_with(&name, &plan)?;
        let begun = recordings.timeline_folder(&recording.id).and_then(|folder| if is_running { app.watching.record_running(&recording.id, &path, &plan, &folder) } else { app.watching.record(&recording.id, &path, &recording.name, &plan, &folder) });
        if let Err(error) = begun {
            app.results.drop(&recording.id);
            recordings.forget(&recording.id)?;
            return Err(error);
        }
        Ok(recording)
    })
    .await
}

#[tauri::command]
async fn finish(app: AppHandle, id: String) -> Answer<Recording> {
    alone(app, move |app| {
        // Listening ends first. Comparing takes a while, and nothing of that belongs to the installer.
        if let Some((activity, _, timeline)) = app.watching.stop(&id) {
            timeline.save(u64::MAX)?;
            app.rules.look_at_files(&timeline);
            app.rules.look_at_memory(&timeline);
            app.results.keep(&id, Kept::Activity(activity));
            app.results.keep(&steps(&id), Kept::Timeline(timeline));
        }
        // They may also be from an earlier try that failed later on.
        let (activity, timeline) = (app.results.get(&id), app.results.get(&steps(&id)));
        let activity = activity.as_deref().and_then(|kept| if let Kept::Activity(activity) = kept { Some(activity) } else { None });
        let timeline = timeline.as_deref().and_then(|kept| if let Kept::Timeline(timeline) = kept { Some(&**timeline) } else { None });
        Recordings::new(&app.setup).finish(&id, activity, timeline)
    })
    .await
}

#[tauri::command]
async fn look(app: AppHandle, id: String) -> Answer<Vec<Item>> {
    aside(app, move |app| {
        let items = Recordings::new(&app.setup).look(&id)?;
        app.results.keep(&format!("changes:{id}"), Kept::Changes(items.clone()));
        Ok(items)
    })
    .await
}

/// The numbers of a finished recording that was also watched.
#[tauri::command]
async fn recorded(app: AppHandle, id: String) -> Answer<Seen> {
    aside(app, move |app| {
        let recordings = Recordings::new(&app.setup);
        let activity = recordings.activity(&id)?;
        let overview = lists::overview(&activity);
        app.results.keep(&id, Kept::Activity(activity));
        // Older recordings have none.
        let timeline = recordings.timeline(&id).ok().map(Arc::new);
        let progress = timeline.as_ref().map(|timeline| Short::new(Progress { steps: timeline.len(), lost: timeline.lost(), is_over: true, is_full: false, is_reading_memory: false, processes: timeline.processes() }, timeline));
        if let Some(timeline) = timeline {
            app.results.keep(&steps(&id), Kept::Timeline(timeline));
        }
        Ok(Seen { overview, progress })
    })
    .await
}

#[tauri::command]
async fn forget(app: AppHandle, id: String) -> Answer<()> {
    alone(app, move |app| {
        drop(app.watching.stop(&id));
        app.results.drop(&id);
        Recordings::new(&app.setup).forget(&id)
    })
    .await
}

// ---- removing

#[tauri::command]
async fn removals(app: AppHandle) -> Answer<Vec<Summary>> {
    aside(app, |app| Ok(Removals::new(&app.setup).list()?.iter().map(Summary::from).collect())).await
}

#[tauri::command]
async fn remove(app: AppHandle, id: String, indexes: Vec<usize>) -> Answer<Summary> {
    alone(app, move |app| Removals::new(&app.setup).remove(&id, &indexes).map(|removal| Summary::from(&removal))).await
}

#[tauri::command]
async fn restore(app: AppHandle, id: String) -> Answer<Summary> {
    alone(app, move |app| Removals::new(&app.setup).restore(&id).map(|removal| Summary::from(&removal))).await
}

#[tauri::command]
async fn discard(app: AppHandle, id: String) -> Answer<()> {
    alone(app, move |app| Removals::new(&app.setup).discard(&id)).await
}

// ---- files

fn signed(path: &str) -> (&'static str, Option<String>) {
    match signature::check(path) {
        Signature::Valid(name) => ("valid", Some(name)),
        Signature::Invalid => ("invalid", None),
        Signature::Unsigned => ("unsigned", None),
        Signature::Unknown => ("unknown", None),
    }
}

#[tauri::command]
async fn pick_files(app: AppHandle) -> Answer<Vec<String>> {
    let window = app.clone();
    aside(app, move |_| Ok(window.dialog().file().blocking_pick_files().unwrap_or_default().into_iter().filter_map(|file| file.into_path().ok()).map(|file| file.to_string_lossy().into_owned()).collect())).await
}

#[tauri::command]
async fn pick_program(app: AppHandle) -> Answer<Option<String>> {
    let window = app.clone();
    aside(app, move |_| Ok(window.dialog().file().add_filter("Programs and scripts", &[&["exe", "msi"], &plan::SCRIPTS[..]].concat()).blocking_pick_file().and_then(|file| file.into_path().ok()).map(|file| file.to_string_lossy().into_owned()))).await
}

/// Files from the right-click menu, each once.
#[tauri::command]
fn waiting_files(app: State<App>) -> Vec<Waiting> {
    app.waiting.lock().map(|mut waiting| std::mem::take(&mut *waiting)).unwrap_or_default()
}

#[tauri::command]
async fn icon(app: AppHandle, path: String) -> Answer<Option<String>> {
    let draw = |path: &str| {
        // Installed programs name their icon themselves. Never one on another PC.
        if !Path::new(path).is_absolute() || path.starts_with(r"\\") {
            return None;
        }
        let icon = icons::of_program(path, 32)?;
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, icon.width, icon.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.write_header().ok()?.write_image_data(&icon.rgba).ok()?;
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
    };
    aside(app, move |_| Ok(draw(&path))).await
}

/// Shows a file or folder in Explorer. It is never opened.
#[tauri::command]
fn show_path(path: String) -> Answer<()> {
    if path.starts_with(r"\\") || !Path::new(&path).exists() {
        return Err("It does not exist any more".into());
    }
    system::show(&path).map_err(|error| error.to_string())
}

// ---- watching

#[tauri::command]
async fn running(app: AppHandle) -> Answer<Vec<Running>> {
    aside(app, |app| watching::running(&app.setup.windows)).await
}

/// The name of the timeline of a watch.
fn steps(source: &str) -> String {
    format!("steps:{source}")
}

/// Joins an app that runs. `source` is the name of the watch from now on.
#[tauri::command]
async fn watch(app: AppHandle, source: String, path: String) -> Answer<()> {
    aside(app, move |app| app.watching.start(&source, &path)).await
}

/// Starts a program and watches it from its first instruction on. Only a click gets here.
#[tauri::command]
async fn launch(app: AppHandle, source: String, path: String, words: String) -> Answer<()> {
    aside(app, move |app| app.watching.launch(&source, &path, &words)).await
}

/// After a crash the probe stays out of an app, until somebody asks for it.
#[tauri::command]
async fn trust(app: AppHandle, path: String) -> Answer<()> {
    aside(app, move |app| app.watching.trust(&path)).await
}

/// Looks at the memory of everything in a watch, as it is now.
#[tauri::command]
async fn read_memory(app: AppHandle, source: String) -> Answer<()> {
    aside(app, move |app| app.watching.look_at_memory(&source)).await
}

/// The state of a watch without the list of its processes, which can be long.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Short {
    steps: usize,
    lost: u64,
    is_over: bool,
    is_full: bool,
    is_reading_memory: bool,
    processes: usize,
    /// Processes without the probe, and the reason for the first of them.
    outside: usize,
    reason: Option<String>,
    /// Code that was only in memory, and addresses and paths from there.
    held: usize,
    words: usize,
}

impl Short {
    fn new(progress: Progress, timeline: &Timeline) -> Self {
        let (held, words) = timeline.memory_counts();
        let outside: Vec<&String> = progress.processes.iter().filter(|process| process.id != 0).filter_map(|process| if let Depth::Outside(why) = &process.depth { Some(why) } else { None }).collect();
        Self { held, words, steps: timeline.len(), lost: progress.lost, is_over: progress.is_over, is_full: progress.is_full, is_reading_memory: progress.is_reading_memory, processes: progress.processes.len(), outside: outside.len(), reason: outside.first().map(|why| (*why).clone()) }
    }
}

#[derive(serde::Serialize)]
struct Seen {
    overview: Overview,
    progress: Option<Short>,
}

fn keep_seen(app: &App, source: &str, activity: Activity, progress: Progress, timeline: Arc<Timeline>) -> Seen {
    let overview = lists::overview(&activity);
    let progress = Some(Short::new(progress, &timeline));
    app.results.keep(source, Kept::Activity(activity));
    app.results.keep(&steps(source), Kept::Timeline(timeline));
    Seen { overview, progress }
}

/// Keeps what was seen so far for the tables, and returns the numbers.
#[tauri::command]
async fn seen(app: AppHandle, source: String) -> Answer<Option<Seen>> {
    let handle = app.clone();
    aside(app, move |app| {
        let Some(((activity, progress), timeline)) = app.watching.so_far(&source).zip(app.watching.timeline(&source)) else { return Ok(None) };
        if timeline.has_unread_memory() {
            // It takes a while. What it finds is there the next time.
            let (handle, timeline) = (handle, Arc::clone(&timeline));
            std::thread::spawn(move || handle.state::<App>().rules.look_at_memory(&timeline));
        }
        Ok(Some(keep_seen(app, &source, activity, progress, timeline)))
    })
    .await
}

/// Ends the watch and gives the final numbers.
#[tauri::command]
async fn stop(app: AppHandle, source: String) -> Answer<Option<Seen>> {
    aside(app, move |app| {
        let Some((activity, progress, timeline)) = app.watching.stop(&source) else { return Ok(None) };
        timeline.save(u64::MAX)?;
        app.rules.look_at_files(&timeline);
        app.rules.look_at_memory(&timeline);
        timeline.finish()?;
        Ok(Some(keep_seen(app, &source, activity, progress, timeline)))
    })
    .await
}

// ---- apps

#[tauri::command]
async fn installed(app: AppHandle) -> Answer<Vec<Installed>> {
    aside(app, |app| {
        let found = apps::installed(&app.setup);
        app.results.keep("apps", Kept::Apps(found.clone()));
        Ok(found)
    })
    .await
}

#[tauri::command]
async fn locations(app: AppHandle, id: String) -> Answer<Vec<Location>> {
    aside(app, move |app| {
        let found = apps::installed(&app.setup).into_iter().find(|app| app.id == id).ok_or_else(|| io::Error::other("It is not installed any more"))?;
        let places = places::locations(&app.setup, &found)?;
        app.results.keep(&format!("places:{id}"), Kept::Places(places.clone()));
        Ok(places)
    })
    .await
}

#[tauri::command]
async fn uninstall(app: AppHandle, id: String) -> Answer<Recording> {
    alone(app, move |app| apps::uninstall(&app.setup, &id)).await
}

/// Only lists what would go. The window shows it, and `remove` takes what is picked there.
#[tauri::command]
async fn uninstall_by_hand(app: AppHandle, id: String) -> Answer<Recording> {
    alone(app, move |app| apps::by_hand(&app.setup, &id)).await
}

// ---- rules

/// The table asks for them by the name "rules". `again` reads the files anew.
#[tauri::command]
async fn rules(app: AppHandle, again: bool) -> Answer<Vec<Entry>> {
    aside(app, move |app| {
        let rules = if again { app.rules.reload()? } else { app.rules.now()? };
        app.results.keep("rules", Kept::Rules(rules.book.entries.clone()));
        Ok(rules.book.entries.clone())
    })
    .await
}

#[tauri::command]
async fn set_rules(app: AppHandle, ids: Vec<String>, on: bool) -> Answer<()> {
    alone(app, move |app| app.rules.set(&ids, on)).await
}

/// What the rules find in old recordings, under the name "tried". Tells how many findings there are.
#[tauri::command]
async fn try_rules(app: AppHandle) -> Answer<usize> {
    aside(app, |app| {
        let tried = app.rules.try_on_recordings(&app.setup)?;
        let count = tried.len();
        app.results.keep("tried", Kept::Tried(tried));
        Ok(count)
    })
    .await
}

/// Shows the folder for the person's own rules.
#[tauri::command]
async fn show_rules(app: AppHandle) -> Answer<()> {
    aside(app, |app| {
        std::fs::create_dir_all(&app.rules.folder)?;
        system::show(&app.rules.folder.to_string_lossy())
    })
    .await
}

// ---- the rest

#[tauri::command]
fn menu_is_on(app: State<App>, entry: menu::Entry) -> bool {
    menu::is_on(&app.setup, entry)
}

#[tauri::command]
fn set_menu(app: State<App>, entry: menu::Entry, on: bool) -> Answer<()> {
    menu::set(&app.setup, entry, on).map_err(|error| error.to_string())
}

#[tauri::command]
fn open_installed_apps() -> Answer<()> {
    system::open_installed_apps().map_err(|error| error.to_string())
}

/// `what` and `path` say what to go on with, such as "watch" and a program.
#[tauri::command]
async fn restart_as_administrator(app: AppHandle, what: Option<String>, path: Option<String>) -> Answer<()> {
    // The second window may open only after this one has let go.
    app.state::<App>().busy.try_lock().map(drop).map_err(|_| "Still busy with something else".to_owned())?;
    let option = match what.as_deref() {
        Some("watch") => Some("--watch"),
        Some("install") => Some("--install"),
        Some("sandbox") => Some("--sandbox"),
        _ => None,
    };
    system::start_as_administrator(option.zip(path.as_deref())).map_err(|error| {
        if cfg!(windows) { "Windows did not allow it".to_owned() } else { error.to_string() }
    })?;
    app.exit(0);
    Ok(())
}

fn main() {
    let Some(setup) = Setup::for_this_pc() else { return };
    if std::env::args().nth(1).as_deref() == Some(sandbox::HYPER_V) {
        return sandbox::switch_hyper_v_on();
    }
    let test_data: Option<PathBuf> = std::env::var_os("RESIDUE_PLACE").or_else(|| std::env::var_os("RESIDUE_DATA")).filter(|_| ONLY_TESTS).map(|place| PathBuf::from(place).join("WebView"));
    console::init(env!("CARGO_PKG_VERSION"), system::is_administrator(), ONLY_TESTS, &setup.data.to_string_lossy());
    let words: Vec<String> = std::env::args().collect();
    // The probe lies next to the app.
    let folder = std::env::current_exe().ok().and_then(|file| file.parent().map(Path::to_owned)).unwrap_or_default();
    let mut builder = tauri::Builder::default().plugin(tauri_plugin_dialog::init());
    if test_data.is_none() && !system::is_administrator() {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, words, _| {
            // Several files at once start several of us. The window fetches them when it is ready.
            if let Some(file) = asked_for(&words).filter(|file| matches!(file.what, "analyze" | "sandbox")) {
                if let Ok(mut waiting) = app.state::<App>().waiting.lock() {
                    waiting.push(file);
                }
                let _ = app.emit("waiting", ());
            }
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }));
    }
    builder
        .manage(App { machines: Machines::new(&setup, &folder, sandbox::pretend()), arrival: Arrival::new(&setup, sandbox::origin()), runs: Runs::default(), rules: Rulebook::new(&setup), watching: Watching::new(&setup, &folder), setup, busy: Mutex::new(()), analyses: Default::default(), results: Results::default(), waiting: Mutex::new(asked_for(&words).into_iter().collect()), test_data: test_data.clone() })
        .invoke_handler(tauri::generate_handler![
            about, progress, recordings, start, program, record, finish, look, recorded, forget, removals, remove, restore, discard, files::analyze, files::deeper, files::code_rows, files::code_find, files::code_ties, files::code_sheet, files::code_drawn, files::code_steps, files::bytes, files::find, files::compare, files::unlock, pick_files, pick_program, waiting_files, icon, show_path,
            running, watch, launch, read_memory, trust, seen, stop, installed, locations, uninstall, uninstall_by_hand, menu_is_on, set_menu, open_installed_apps, restart_as_administrator,
            pop_out, console_is_on, set_console, console_log,
            rules, set_rules, try_rules, show_rules, results::graph, results::links, results::findings, results::detail, results::page, results::indexes, results::text, results::export, results::save, results::close,
            past::all_recordings, past::summarize, past::ask, past::compare_runs, past::describe, past::keep, past::moment, past::report,
            sandbox::sandboxes, sandbox::making, sandbox::make_machine, sandbox::update_machine, sandbox::remove_machine, sandbox::pick_image, sandbox::pick_folder, sandbox::arriving, sandbox::suggest_folder, sandbox::set_up, sandbox::open_windows_download, sandbox::use_downloaded_image, sandbox::hide_to_tray, sandbox::pause_setup, sandbox::go_on_with_setup, sandbox::cancel_setup, sandbox::show_terms, sandbox::turn_on_hyper_v, sandbox::check_options,
            sandbox::run_in_sandbox, sandbox::sandbox_now, sandbox::sandbox_screen, sandbox::sandbox_order, sandbox::stop_sandbox, sandbox::sandbox_run, sandbox::picture, sandbox::save_packets, sandbox::save_all
        ])
        .setup(move |app| {
            let is_test = test_data.is_some();
            let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
                .title("Residue").background_color(WINDOW_BG).decorations(false).shadow(true).inner_size(1240.0, 780.0).min_inner_size(760.0, 480.0).center();
            if let Some(folder) = test_data {
                window = window.data_directory(folder);
            }
            let built = window.build()?;
            if !is_test {
                let show_window = |app: &AppHandle| {
                    if let Some(window) = app.get_webview_window("main") {
                        let _ = window.show();
                        let _ = window.unminimize();
                        let _ = window.set_focus();
                    }
                };
                let open = MenuItemBuilder::with_id("open", "Open Residue").build(app)?;
                let quit = MenuItemBuilder::with_id("quit", "Quit").build(app)?;
                let menu = MenuBuilder::new(app).items(&[&open, &quit]).build()?;
                let mut tray = TrayIconBuilder::with_id("main").menu(&menu).tooltip("Residue").show_menu_on_left_click(false)
                    .on_menu_event(move |app, event| match event.id().as_ref() {
                        "open" => show_window(app),
                        "quit" => app.exit(0),
                        _ => {}
                    })
                    .on_tray_icon_event(move |tray, event| {
                        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                            show_window(tray.app_handle());
                        }
                    });
                if let Some(icon) = app.default_window_icon().cloned() {
                    tray = tray.icon(icon);
                }
                let _ = tray.build(app);
                // Keep the hidden-icons tooltip updated with live download or VM progress,
                // and pop a Windows notification once if VM setup pauses waiting for 4 GB RAM.
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let mut last = String::new();
                    let mut warned_ram = false;
                    loop {
                        let state = handle.state::<App>();
                        let now = state.arrival.now();
                        let making = state.machines.making();
                        let needs_ram = is_waiting_for_ram(making.is_busy, &making.step);
                        if needs_ram && !warned_ram {
                            warned_ram = true;
                            console::log(
                                "warn",
                                "VM",
                                "Waiting for 4 GB of free RAM",
                                Some("Close some apps to continue setting up the sandbox"),
                            );
                            residue_platform::notify::warn(
                                "Residue needs 4 GB of free RAM",
                                "Close some apps to continue setting up the sandbox machine.",
                            );
                        } else if !needs_ram {
                            warned_ram = false;
                        }
                        let tip = if making.is_busy && !making.step.is_empty() {
                            format!("Residue: {} % {}", making.percent, making.step)
                        } else {
                            match now.step {
                                Step::Loading if now.all > 0 => format!("Residue: Downloading Windows {}%", (now.done.saturating_mul(100) / now.all).min(100)),
                                Step::Loading => "Residue: Downloading Windows".into(),
                                Step::Waiting if now.done > 0 => format!("Residue: Downloading Windows ({:.1} GB)", now.done as f64 / 1_073_741_824.0),
                                Step::Waiting => "Residue: Waiting for Windows download".into(),
                                Step::Paused => "Residue: Windows download paused".into(),
                                Step::Ready => "Residue: Windows is ready".into(),
                                Step::Making => "Residue: Making the sandbox machine".into(),
                                Step::Failed => "Residue: Sandbox setup needs you".into(),
                                Step::None => "Residue".into(),
                            }
                        };
                        if tip != last {
                            if let Some(icon) = handle.tray_by_id("main") {
                                let _ = icon.set_tooltip(Some(&tip));
                            }
                            last = tip;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(2));
                    }
                });
                // Closing the window while Windows is downloading or the VM is being built hides to the tray.
                let handle = app.handle().clone();
                built.on_window_event(move |event| {
                    if let WindowEvent::CloseRequested { api, .. } = event
                        && matches!(handle.state::<App>().arrival.now().step, Step::Loading | Step::Waiting | Step::Making)
                    {
                        api.prevent_close();
                        if let Some(window) = handle.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                });
            }
            // What was begun before goes on.
            sandbox::go_on(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app could not start")
        .run(|app, event| {
            // Windows would go on collecting events for nobody.
            if let tauri::RunEvent::Exit = event {
                console::log("warn", "APP", "Shutting down Residue", Some("stopping watches, downloads, and sandboxes"));
                app.state::<App>().watching.stop_all();
                app.state::<App>().arrival.stop();
                app.state::<App>().runs.stop_all(&app.state::<App>().machines);
            }
        });
}

/// Whether the sandbox builder is paused waiting for 4 GB of free RAM.
fn is_waiting_for_ram(is_busy: bool, step: &str) -> bool {
    is_busy && step.contains("4 GB of free memory")
}

#[cfg(test)]
mod tests {
    use super::{is_waiting_for_ram, pop_position};

    #[test]
    fn detects_low_ram_wait_step() {
        assert!(is_waiting_for_ram(true, "Waiting for 4 GB of free memory. Close some apps"));
        assert!(!is_waiting_for_ram(false, "Waiting for 4 GB of free memory. Close some apps"));
        assert!(!is_waiting_for_ram(true, "Setting up Windows"));
    }

    #[test]
    fn pop_position_preserves_multi_monitor_coords() {
        assert_eq!(pop_position(Some(400), Some(200)), Some((240.0, 176.0)));
        assert_eq!(pop_position(Some(-800), Some(100)), Some((-960.0, 76.0)));
        assert_eq!(pop_position(None, Some(100)), None);
        assert_eq!(pop_position(Some(100_000), Some(100)), None);
    }
}
