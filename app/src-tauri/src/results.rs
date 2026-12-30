//! Results stay here with all their rows. The window asks for pages of them by name.

use std::{collections::HashMap, io, path::PathBuf, sync::{Arc, Mutex}};

use residue_engine::{graph::{Graph, Links}, lists::{Kept, List, Page, Query}, recording::Recordings, timeline::{Detail, Timeline}};
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use crate::{Answer, App, aside};

#[derive(Default)]
pub struct Results(Mutex<HashMap<String, Arc<Kept>>>);

impl Results {
    pub fn keep(&self, source: &str, kept: Kept) {
        if let Ok(mut all) = self.0.lock() {
            all.insert(source.to_owned(), Arc::new(kept));
        }
    }

    pub fn get(&self, source: &str) -> Option<Arc<Kept>> {
        self.0.lock().ok()?.get(source).cloned()
    }

    /// Also what was made from it.
    pub fn drop(&self, source: &str) {
        if let Ok(mut all) = self.0.lock() {
            // "findings:steps:<source>"
            all.retain(|name, _| name != source && !name.strip_suffix(source).is_some_and(|made| made.ends_with(':')));
        }
    }

    pub fn need(&self, source: &str) -> io::Result<Arc<Kept>> {
        self.get(source).ok_or_else(|| io::Error::other("This result is not there any more"))
    }
}

fn no_list() -> io::Error {
    io::Error::other("There is no such list")
}

/// Works with the timeline of a watch or a recording.
pub async fn with_timeline<T: Send + 'static>(app: AppHandle, source: String, job: impl FnOnce(&App, &Timeline) -> Option<T> + Send + 'static) -> Answer<T> {
    aside(app, move |app| if let Kept::Timeline(timeline) = &*app.results.need(&source)? { job(app, timeline) } else { None }.ok_or_else(no_list)).await
}

/// Who started, changed or used whom.
#[tauri::command]
pub async fn graph(app: AppHandle, source: String) -> Answer<Graph> {
    with_timeline(app, source, |_, timeline| timeline.graph()).await
}

/// Everything about one file, key, host or process.
#[tauri::command]
pub async fn links(app: AppHandle, source: String, name: String) -> Answer<Links> {
    with_timeline(app, source, move |_, timeline| timeline.links(&name)).await
}

#[derive(serde::Serialize)]
pub struct Verdict {
    /// 0 to 10.
    score: u8,
    findings: usize,
    gaps: Vec<String>,
}

/// What the steps mean, with the rules that are on right now. The list is kept under the same name.
#[tauri::command]
pub async fn findings(app: AppHandle, source: String) -> Answer<Verdict> {
    let name = source.clone();
    with_timeline(app, source, move |app, timeline| {
        let found = timeline.findings(&app.rules.now().ok()?.book)?;
        let verdict = Verdict { score: found.score, findings: found.findings.len(), gaps: found.gaps };
        app.results.keep(&format!("findings:{name}"), Kept::Findings(found.findings));
        Some(verdict)
    })
    .await
}

/// One page, searched, filtered and sorted over everything.
#[tauri::command]
pub async fn page(app: AppHandle, source: String, list: List, query: Query) -> Answer<Page> {
    aside(app, move |app| app.results.need(&source)?.page(list, &query).ok_or_else(no_list)).await
}

/// The places of everything that fits, to pick all of it.
#[tauri::command]
pub async fn indexes(app: AppHandle, source: String, list: List, query: Query) -> Answer<Vec<usize>> {
    aside(app, move |app| app.results.need(&source)?.indexes(list, &query).ok_or_else(no_list)).await
}

/// The picked rows, or everything that fits, for the clipboard.
#[tauri::command]
pub async fn text(app: AppHandle, source: String, list: List, query: Query, picked: Vec<usize>) -> Answer<String> {
    aside(app, move |app| app.results.need(&source)?.text(list, &query, &picked).ok_or_else(no_list)).await
}

/// The same as a file. Asks where to save.
#[tauri::command]
pub async fn export(app: AppHandle, source: String, list: List, query: Query, picked: Vec<usize>, name: String) -> Answer<bool> {
    let window = app.clone();
    aside(app, move |app| {
        let text = app.results.need(&source)?.text(list, &query, &picked).ok_or_else(no_list)?;
        save_as(&window, &name, "tsv", &text)
    })
    .await
}

/// One step of a timeline in full. The stack of calls gets its names now, because that takes a moment.
#[tauri::command]
pub async fn detail(app: AppHandle, source: String, index: usize) -> Answer<Detail> {
    with_timeline(app, source, move |_, timeline| timeline.detail(index)).await
}

/// Everything that was seen or read, as a file. Asks where to save.
#[tauri::command]
pub async fn save(app: AppHandle, source: String, name: String) -> Answer<bool> {
    let window = app.clone();
    aside(app, move |app| {
        let text = match &*app.results.need(&source)? {
            Kept::Activity(activity) => serde_json::to_string_pretty(activity),
            Kept::Report(report) => serde_json::to_string_pretty(report),
            _ => return Err(no_list()),
        }?;
        save_as(&window, &name, "json", &text)
    })
    .await
}

/// A tab was closed. Its watch ends, and its results go.
#[tauri::command]
pub async fn close(app: AppHandle, source: String) -> Answer<()> {
    aside(app, move |app| {
        // The watch of an installer belongs to its recording and goes on.
        if Recordings::new(&app.setup).get(&source).is_err() {
            drop(app.watching.stop(&source));
            app.runs.stop(&source);
            app.results.drop(&source);
        }
        Ok(())
    })
    .await
}

/// Without anything that Windows does not allow in one.
pub fn file_name(name: &str) -> String {
    name.chars().map(|letter| if r#"\/:*?"<>|"#.contains(letter) || letter.is_control() { '_' } else { letter }).collect()
}

/// Where to save something. Nothing if the person changed their mind. The whole-app test cannot click in that window, so it has a folder.
pub fn ask_where(app: &AppHandle, name: &str, ending: &str) -> Option<PathBuf> {
    if let Some(place) = std::env::var_os("RESIDUE_PLACE").filter(|_| residue_engine::ONLY_TESTS) {
        return Some(PathBuf::from(place).join(format!("{}.{ending}", file_name(name))));
    }
    app.dialog().file().set_file_name(format!("{}.{ending}", file_name(name))).add_filter(ending.to_uppercase(), &[ending]).blocking_save_file()?.into_path().ok()
}

fn save_as(app: &AppHandle, name: &str, ending: &str, text: &str) -> io::Result<bool> {
    let Some(file) = ask_where(app, name, ending) else { return Ok(false) };
    std::fs::write(file, text).map(|()| true)
}
