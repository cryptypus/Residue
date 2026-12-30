//! Recordings of the past: the list of all, questions about them, two of them side by side, and reports.

use std::{io, path::PathBuf};

use residue_engine::{
    asking::{self, Asked},
    comparing::{self, Balance},
    lists::Kept,
    recording::{Brief, Listed, Recording, Recordings},
    replay::Moment,
    report::Dossier,
};
use tauri::AppHandle;

use crate::{Answer, App, alone, aside, results::{ask_where, with_timeline}, steps};

/// The table asks for them by the name "recordings". Those without a summary wait for `summarize`.
#[tauri::command]
pub async fn all_recordings(app: AppHandle) -> Answer<Vec<Listed>> {
    aside(app, |app| {
        let found = Recordings::new(&app.setup).listed(&*app.rules.now()?)?;
        app.results.keep("recordings", Kept::Recordings(found.clone()));
        Ok(found)
    })
    .await
}

#[tauri::command]
pub async fn summarize(app: AppHandle, id: String) -> Answer<Brief> {
    aside(app, move |app| Recordings::new(&app.setup).summarize(&id, &*app.rules.now()?)).await
}

/// The rows are kept under the name "asked".
#[tauri::command]
pub async fn ask(app: AppHandle, text: String) -> Answer<Asked> {
    aside(app, move |app| {
        let (asked, answer) = asking::ask(&app.setup, &app.rules.now()?.book, &text)?;
        app.results.keep("asked", match answer {
            asking::Answer::Hits(hits) => Kept::Hits(hits),
            asking::Answer::Bundles(bundles) => Kept::Bundles(bundles),
        });
        Ok(asked)
    })
    .await
}

/// The rows are kept under the name `source`.
#[tauri::command]
pub async fn compare_runs(app: AppHandle, source: String, left: String, right: String) -> Answer<Balance> {
    aside(app, move |app| {
        let (balance, rows) = comparing::compare(&app.setup, &app.rules.now()?.book, &left, &right)?;
        app.results.keep(&source, Kept::Differences(rows));
        Ok(balance)
    })
    .await
}

#[tauri::command]
pub async fn describe(app: AppHandle, id: String, name: String, tags: Vec<String>, note: String) -> Answer<Recording> {
    alone(app, move |app| Recordings::new(&app.setup).describe(&id, &name, &tags, &note)).await
}

/// Makes a recording of a watch that has ended.
#[tauri::command]
pub async fn keep(app: AppHandle, source: String, name: String) -> Answer<Recording> {
    alone(app, move |app| {
        let (activity, timeline) = (app.results.need(&source)?, app.results.need(&steps(&source))?);
        let (Kept::Activity(activity), Kept::Timeline(timeline)) = (&*activity, &*timeline) else { return Err(io::Error::other("There is nothing to keep")) };
        Recordings::new(&app.setup).keep_watch(&name, activity, timeline)
    })
    .await
}

/// `time` in microseconds since the start.
#[tauri::command]
pub async fn moment(app: AppHandle, source: String, time: u64) -> Answer<Moment> {
    with_timeline(app, source, move |_, timeline| timeline.moment(time)).await
}

#[derive(Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Html,
    Json,
    Stix,
}

/// Asks where to save first, because gathering everything takes a moment. False if nothing was picked.
#[tauri::command]
pub async fn report(app: AppHandle, id: String, name: String, format: Format) -> Answer<bool> {
    let window = app.clone();
    aside(app, move |app| {
        let (name, ending) = match format {
            Format::Html => (name, "html"),
            Format::Json => (name, "json"),
            Format::Stix => (format!("{name}.stix"), "json"),
        };
        let Some(file) = ask_where(&window, &name, ending) else { return Ok(false) };
        write(app, &id, format, file).map(|()| true)
    })
    .await
}

fn write(app: &App, id: &str, format: Format, file: PathBuf) -> io::Result<()> {
    let all = Dossier::gather(&app.setup, &*app.rules.now()?, id)?;
    std::fs::write(file, match format {
        Format::Html => all.html(),
        Format::Json => all.json()?,
        Format::Stix => all.stix()?,
    })
}
