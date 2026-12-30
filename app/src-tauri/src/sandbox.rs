//! Commands about the sandbox. Files run there, never on this PC.

use std::{collections::HashMap, fs::{self, File}, io::{self, Read}, path::{Path, PathBuf}, sync::{Arc, Mutex, atomic::{AtomicUsize, Ordering}}, time::{Duration, Instant}};

use base64::Engine;
use residue_engine::{ONLY_TESTS, Setup, lists::Kept, reader::Reader, recording::Recording, sandboxed::Run};
use residue_sandbox::{
    guest::{self, Inside},
    host::{self, Live, Sample, Stage},
    arrival::{self, Arrival, Arriving, Origin},
    machine::{Machines, Part, Pretend, Sandboxes},
    progress::Making,
    words::{self, Ears, Mouth, Options, State, ToGuest},
};
use sha2::{Digest, Sha256};
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::{Answer, App, alone, aside, files::local, results::{ask_where, file_name}};

/// The runs that go on, by the name of their tab. Those without a machine wait for one.
#[derive(Default)]
pub struct Runs {
    all: Mutex<HashMap<String, Arc<Live>>>,
}

impl Runs {
    fn get(&self, source: &str) -> Option<Arc<Live>> {
        self.all.lock().ok()?.get(source).cloned()
    }

    fn need(&self, source: &str) -> io::Result<Arc<Live>> {
        self.get(source).ok_or_else(|| io::Error::other("It is over"))
    }

    pub fn stop(&self, source: &str) {
        if let Some(live) = self.get(source) {
            live.stop();
        }
    }

    /// The machines are turned off before the app goes, if that does not take too long.
    pub fn stop_all(&self, machines: &Machines) {
        self.all.lock().map(|all| all.values().for_each(|live| live.stop())).unwrap_or_default();
        let since = Instant::now();
        while !machines.is_free() && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// Tests of the whole app have no machine. The inside runs next to the app, and takes nothing but the sample of this project.
pub fn pretend() -> Option<Pretend> {
    fn start(setup: &Setup) -> io::Result<(Ears, Mouth)> {
        if !setup.only_tests {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let (one, other) = residue_platform::line::pair()?;
        let data = setup.data.join("guest");
        let probes = std::env::current_exe()?.parent().map(Path::to_owned).unwrap_or_default();
        let own = Setup { data: data.join("data"), windows: setup.windows.clone(), folders: setup.folders.clone(), keys: setup.keys.clone(), only_tests: true };
        let inside = Inside { setup: own, probes, files: data.join("files"), home: data.join("home"), is_machine: false, cable: Mutex::new(Err("Tests have no network".into())) };
        std::thread::spawn(move || {
            let (ears, mouth) = words::over_stream(other)?;
            let before = guest::prepare(&inside.setup)?;
            guest::serve(ears, mouth, &inside, &before)
        });
        words::over_stream(one)
    }
    (ONLY_TESTS && std::env::var_os("RESIDUE_PLACE").is_some()).then_some(start as Pretend)
}

// ---- the machine

#[tauri::command]
pub async fn sandboxes(app: AppHandle) -> Answer<Sandboxes> {
    aside(app, |app| Ok(app.machines.look())).await
}

#[tauri::command]
pub async fn making(app: AppHandle) -> Answer<Making> {
    aside(app, |app| Ok(app.machines.making())).await
}

/// `agreed` is the person's yes to the licence of the Windows in the image.
#[tauri::command]
pub async fn make_machine(app: AppHandle, image: String, folder: String, agreed: bool) -> Answer<()> {
    aside(app, move |app| {
        if !agreed {
            return Err(io::Error::other("The licence comes first"));
        }
        app.machines.make(&image, &folder)
    })
    .await
}

#[tauri::command]
pub async fn update_machine(app: AppHandle, id: String) -> Answer<()> {
    aside(app, move |app| app.machines.update(&id)).await
}

#[tauri::command]
pub async fn remove_machine(app: AppHandle, id: String) -> Answer<()> {
    aside(app, move |app| app.machines.remove(&id)).await
}

#[tauri::command]
pub async fn pick_image(app: AppHandle) -> Answer<Option<String>> {
    let window = app.clone();
    aside(app, move |_| Ok(window.dialog().file().add_filter("Windows", &["iso"]).blocking_pick_file().and_then(|file| file.into_path().ok()).map(|file| file.to_string_lossy().into_owned()))).await
}

/// The machine gets a folder of its own in the one that is picked.
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Answer<Option<String>> {
    let window = app.clone();
    aside(app, move |_| Ok(window.dialog().file().blocking_pick_folder().and_then(|folder| folder.into_path().ok()).map(|folder| folder.join("Residue machine").to_string_lossy().into_owned()))).await
}

// ---- Windows arrives

/// Tests load from a server of their own.
pub fn origin() -> Origin {
    std::env::var("RESIDUE_WINDOWS").ok().filter(|_| ONLY_TESTS).map_or_else(Origin::default, |link| Origin { link, is_test: true })
}

/// Loading and making go on next to everything else.
pub fn go_on(app: AppHandle) {
    std::thread::spawn(move || { let app = app.state::<App>(); app.arrival.go_on(&app.machines); });
}

#[tauri::command]
pub async fn arriving(app: AppHandle) -> Answer<Arriving> {
    aside(app, |app| Ok(app.arrival.now())).await
}

#[tauri::command]
pub async fn suggest_folder(app: AppHandle) -> Answer<String> {
    aside(app, |_| Ok(Arrival::suggest())).await
}

/// `agreed` is the person's yes to the licence of Windows.
/// `mode`: `"normal"` watches Downloads after opening Microsoft's Windows 11 page; `"load"` downloads Evaluation; `"own"` uses `image`.
#[tauri::command]
pub async fn set_up(app: AppHandle, image: Option<String>, folder: String, agreed: bool, mode: Option<String>) -> Answer<()> {
    let handle = app.clone();
    aside(app, move |app| {
        if !agreed {
            return Err(io::Error::other("The licence comes first"));
        }
        if mode.as_deref() == Some("normal") {
            app.arrival.plan_normal(&folder, None)?;
            if !ONLY_TESTS {
                let _ = residue_platform::system::run(arrival::DOWNLOAD_PAGE, "");
            }
        } else {
            app.arrival.plan_for(image.as_deref(), &folder)?;
        }
        go_on(handle);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn open_windows_download(app: AppHandle) -> Answer<()> {
    aside(app, |_| residue_platform::system::run(arrival::DOWNLOAD_PAGE, "")).await
}

#[tauri::command]
pub async fn use_downloaded_image(app: AppHandle, image: String) -> Answer<()> {
    let handle = app.clone();
    aside(app, move |app| {
        app.arrival.use_image(&image)?;
        go_on(handle);
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn hide_to_tray(app: AppHandle) -> Answer<()> {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
    Ok(())
}

#[tauri::command]
pub async fn pause_setup(app: AppHandle) -> Answer<()> {
    aside(app, |app| app.arrival.pause()).await
}

#[tauri::command]
pub async fn go_on_with_setup(app: AppHandle) -> Answer<()> {
    let handle = app.clone();
    aside(app, move |app| { app.arrival.resume()?; go_on(handle); Ok(()) }).await
}

/// What was loaded is deleted.
#[tauri::command]
pub async fn cancel_setup(app: AppHandle) -> Answer<()> {
    aside(app, |app| app.arrival.cancel()).await
}

/// The page of Microsoft about this Windows, in the browser of the person.
#[tauri::command]
pub async fn show_terms(app: AppHandle) -> Answer<()> {
    aside(app, |_| residue_platform::system::run(arrival::ABOUT, "")).await
}

/// Residue starts itself with this, as administrator, for one thing only.
pub const HYPER_V: &str = "--turn-on-hyper-v";

pub fn switch_hyper_v_on() {
    const ON: &str = "Enable-WindowsOptionalFeature -Online -FeatureName Microsoft-Hyper-V-All -All -NoRestart | Out-Null";
    if !ONLY_TESTS && residue_platform::system::is_administrator() {
        let _ = residue_platform::system::script(ON, &[], Duration::from_secs(900), |_| {});
    }
}

/// Asks Windows for administrator rights and turns Hyper-V on. Windows has to be restarted afterwards, and that is left to the person.
#[tauri::command]
pub async fn turn_on_hyper_v(app: AppHandle) -> Answer<()> {
    aside(app, |app| {
        if ONLY_TESTS || app.machines.look().hyper_v != Part::Off {
            return Err(io::Error::other("Hyper-V cannot be turned on here"));
        }
        residue_platform::system::start_as_administrator(Some((HYPER_V, "yes"))).map_err(|error| {
            if cfg!(windows) { io::Error::other("Windows did not allow it") } else { error }
        })
    })
    .await
}

// ---- a run

/// What is wrong with the choices, before anything starts. Nothing if they are fine.
#[tauri::command]
pub async fn check_options(app: AppHandle, options: Options, link: Option<String>) -> Answer<Option<String>> {
    aside(app, move |_| Ok(host::check(&options, link.as_deref()).err().map(|error| error.to_string()))).await
}

/// A file from inside another one, for as long as it is needed.
struct Copy(PathBuf);

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn sum(file: &Path) -> io::Result<String> {
    let (mut file, mut sum, mut piece) = (File::open(file)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect()),
            count => sum.update(&piece[..count]),
        }
    }
}

/// Runs a file or opens a link, from its start to its end. That takes minutes, and longer if it has to wait for a machine. Only a click gets here.
#[tauri::command]
pub async fn run_in_sandbox(app: AppHandle, source: String, path: String, inside: Vec<u32>, link: Option<String>, name: String, options: Options) -> Answer<Recording> {
    let handle = app.clone();
    aside(app, move |app| {
        let live = Arc::new(Live::default());
        {
            let mut all = app.runs.all.lock().map_err(|_| io::Error::other("Restart Residue"))?;
            if all.contains_key(&source) {
                return Err(io::Error::other("It already runs"));
            }
            all.insert(source.clone(), Arc::clone(&live));
        }
        let result = match link {
            Some(link) => app.rules.now().and_then(|rules| app.machines.run(&app.setup, Sample { name, file: Path::new(""), link: Some(link), sha256: String::new(), options, rules: &rules.yara, machine: String::new() }, &live)),
            None => local(&path).and_then(|file| run(app, file, &inside, name, options, &live)),
        };
        if let Ok(mut all) = app.runs.all.lock() {
            all.remove(&source);
        }
        // It took minutes, and somebody may be elsewhere by now.
        if let Some(window) = handle.get_webview_window("main").filter(|window| !window.is_focused().unwrap_or(true)) {
            let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
        result
    })
    .await
}

fn run(app: &App, file: &Path, inside: &[u32], name: String, options: Options, live: &Live) -> io::Result<Recording> {
    let copy = if inside.is_empty() { None } else {
        let folder = app.setup.data.join("sandbox");
        fs::create_dir_all(&folder)?;
        // Never under its own name, so that nothing here can start it by accident.
        static COPIES: AtomicUsize = AtomicUsize::new(0);
        let copy = Copy(folder.join(format!("{}-{}.bin", std::process::id(), COPIES.fetch_add(1, Ordering::Relaxed))));
        Reader::new()?.copy(file, inside, &mut File::create(&copy.0)?)?;
        Some(copy)
    };
    let file = copy.as_ref().map_or(file, |copy| &copy.0);
    let rules = app.rules.now()?;
    app.machines.run(&app.setup, Sample { sha256: sum(file)?, name, file, link: None, options, rules: &rules.yara, machine: String::new() }, live)
}

#[derive(serde::Serialize)]
pub struct Now {
    stage: Stage,
    state: State,
    /// Counts the pictures of the screen.
    picture: usize,
}

/// None if nothing runs under this name.
#[tauri::command]
pub async fn sandbox_now(app: AppHandle, source: String) -> Answer<Option<Now>> {
    aside(app, move |app| Ok(app.runs.get(&source).map(|live| { let (stage, state, picture) = live.now(); Now { stage, state, picture } }))).await
}

fn as_url(picture: &[u8]) -> String {
    format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(picture))
}

#[tauri::command]
pub async fn sandbox_screen(app: AppHandle, source: String) -> Answer<Option<String>> {
    aside(app, move |app| Ok(app.runs.get(&source).and_then(|live| live.screen()).map(|picture| as_url(&picture)))).await
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Order {
    /// From 0 to 1 across the screen.
    Move { x: f32, y: f32 },
    Click { x: f32, y: f32, is_right: bool },
    Double { x: f32, y: f32 },
    Scroll { x: f32, y: f32, by: i32 },
    Key(u8),
    /// Held together.
    Keys(Vec<u8>),
    Text(String),
    /// So many seconds more.
    Longer(u32),
}

/// Goes to the machine only.
#[tauri::command]
pub async fn sandbox_order(app: AppHandle, source: String, order: Order) -> Answer<()> {
    aside(app, move |app| {
        let within = |at: f32| if at.is_finite() { at.clamp(0.0, 1.0) } else { 0.0 };
        app.runs.need(&source)?.order(&match order {
            Order::Move { x, y } => ToGuest::Move { x: within(x), y: within(y) },
            Order::Click { x, y, is_right } => ToGuest::Click { x: within(x), y: within(y), is_right },
            Order::Double { x, y } => ToGuest::Double { x: within(x), y: within(y) },
            Order::Scroll { x, y, by } => ToGuest::Scroll { x: within(x), y: within(y), by: by.clamp(-20, 20) },
            Order::Key(code) => ToGuest::Key(code),
            Order::Keys(codes) => ToGuest::Keys(codes.into_iter().take(4).collect()),
            Order::Longer(seconds) => ToGuest::Longer(seconds.min(guest::MOST_SECONDS)),
            Order::Text(text) => ToGuest::Text(text.chars().take(1000).collect()),
        })
    })
    .await
}

#[tauri::command]
pub async fn stop_sandbox(app: AppHandle, source: String) -> Answer<()> {
    aside(app, move |app| { app.runs.stop(&source); Ok(()) }).await
}

// ---- what a run leaves behind

#[derive(serde::Serialize)]
pub struct Left {
    run: Run,
    /// Files that were dropped lie here, as "dropped\3.bin".
    folder: String,
    /// False if there was no network to write down.
    packets: bool,
}

/// The tables ask for it by the name "run:<id>".
#[tauri::command]
pub async fn sandbox_run(app: AppHandle, id: String) -> Answer<Left> {
    aside(app, move |app| {
        let (run, folder) = (host::read(&app.setup, &id)?, host::folder_of(&app.setup, &id)?);
        app.results.keep(&format!("run:{id}"), Kept::Run(run.clone()));
        Ok(Left { run, packets: folder.join("packets.pcapng").is_file(), folder: folder.to_string_lossy().trim_end_matches('\\').to_owned() })
    })
    .await
}

#[tauri::command]
pub async fn picture(app: AppHandle, id: String, number: usize) -> Answer<String> {
    aside(app, move |app| Ok(as_url(&fs::read(host::folder_of(&app.setup, &id)?.join("screens").join(format!("{number}.png")))?))).await
}

/// Reports, screens, packets, dropped files and memory in one locked ZIP. Asks where.
#[tauri::command]
pub async fn save_all(app: AppHandle, id: String, name: String) -> Answer<bool> {
    let window = app.clone();
    aside(app, move |app| {
        let Some(to) = ask_where(&window, &name, "zip") else { return Ok(false) };
        residue_engine::package::save(&app.setup, &*app.rules.now()?, &id, &to).map(|()| true)
    })
    .await
}

/// Saves the packets as a file. Asks where.
#[tauri::command]
pub async fn save_packets(app: AppHandle, id: String, name: String) -> Answer<bool> {
    let window = app.clone();
    alone(app, move |app| {
        let from = host::folder_of(&app.setup, &id)?.join("packets.pcapng");
        let Some(to) = window.dialog().file().set_file_name(format!("{}.pcapng", file_name(&name))).add_filter("PCAP", &["pcapng"]).blocking_save_file().and_then(|file| file.into_path().ok()) else { return Ok(false) };
        fs::copy(from, to).map(|_| true)
    })
    .await
}
