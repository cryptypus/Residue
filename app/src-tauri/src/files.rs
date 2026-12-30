//! Commands about files. Only the isolated reader opens them: they are never run.

use std::{io, path::Path, sync::{Condvar, Mutex}};

use residue_analyze::{Report, code::{Loose, Step, Wanted}};
use residue_engine::{disassembly::{Drawn, Only, CodePlace, Program, CodeRows, Sheet, Ties}, lists::{self, Counts, Kept}, reader::Reader};
use residue_worker::Match;
use tauri::AppHandle;

use crate::{Answer, App, aside, signed};

/// More would only make each of them slower, and the PC with them.
const ANALYSES_AT_ONCE: usize = 2;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    /// The name to ask for tables with.
    source: String,
    /// Without its long lists.
    report: Report,
    counts: Counts,
    /// Something in it needs a password.
    is_locked: bool,
    /// "valid", "invalid", "unsigned" or "unknown"
    signature: &'static str,
    signer: Option<String>,
    /// YARA rules that fit.
    matches: Vec<Match>,
}

/// Gives its place back even if the work in between fails.
struct Turn<'a>(&'a (Mutex<usize>, Condvar));

impl<'a> Turn<'a> {
    fn wait(turns: &'a (Mutex<usize>, Condvar)) -> io::Result<Self> {
        let failed = || io::Error::other("Analysing failed");
        let running = turns.0.lock().map_err(|_| failed())?;
        *turns.1.wait_while(running, |running| *running >= ANALYSES_AT_ONCE).map_err(|_| failed())? += 1;
        Ok(Self(turns))
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        if let Ok(mut running) = self.0.0.lock() {
            *running -= 1;
        }
        self.0.1.notify_one();
    }
}

/// The file, if it is one on this PC.
pub fn local(path: &str) -> io::Result<&Path> {
    let file = Path::new(path);
    if !file.is_absolute() || path.starts_with(r"\\") {
        return Err(io::Error::other("Only files on this PC can be analysed"));
    }
    if file.is_dir() {
        return Err(io::Error::other("This is a folder"));
    }
    std::fs::metadata(file)?;
    Ok(file)
}

/// "file:C:\a.zip|3/0" is the first file in the fourth one in it.
fn source(path: &str, inside: &[u32]) -> String {
    let place: Vec<String> = inside.iter().map(u32::to_string).collect();
    if place.is_empty() { format!("file:{path}") } else { format!("file:{path}|{}", place.join("/")) }
}

/// Reads a file, or one inside of it.
#[tauri::command]
pub async fn analyze(app: AppHandle, path: String, inside: Vec<u32>) -> Answer<Analysis> {
    aside(app, move |app| {
        let file = local(&path)?;
        let _turn = Turn::wait(&app.analyses)?;
        let rules = app.rules.now()?;
        let looked = Reader::new()?.report(file, &inside, &rules.yara)?;
        let Some(mut report) = looked.report.map(|report| *report) else { return Err(io::Error::other("It could not be read")) };
        report.gaps.extend(looked.problems);
        // Windows checks files on the disk only.
        let (signature, signer) = if inside.is_empty() { signed(&path) } else { ("unknown", None) };
        let is_locked = report.gaps.iter().chain(report.contents.iter().filter_map(|entry| entry.gap.as_ref())).any(|gap| gap.contains("Needs a password"));
        let counts = lists::counts(&report);
        let source = source(&path, &inside);
        let short = Report {
            name: report.name.clone(), size: report.size, sha256: report.sha256.clone(), sha1: report.sha1.clone(), md5: report.md5.clone(), family: report.family, kind: report.kind.clone(),
            facts: report.facts.clone(), abilities: report.abilities.clone(), gaps: report.gaps.clone(), ..Report::default()
        };
        app.results.keep(&source, Kept::Report(report));
        Ok(Analysis { source, report: short, counts, is_locked, signature, signer, matches: looked.matches })
    })
    .await
}

#[derive(Debug, Clone, Copy, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Deeper {
    Texts,
    Functions,
    Rows,
}

#[derive(serde::Serialize)]
pub struct Found {
    /// The name to ask for the table with.
    source: String,
    count: usize,
    gaps: Vec<String>,
}

/// Opens what is locked in this file with a password, until the app is closed.
#[tauri::command]
pub async fn unlock(app: AppHandle, path: String, password: String) -> Answer<()> {
    aside(app, move |_| { residue_engine::reader::unlock(local(&path)?, &password); Ok(()) }).await
}

/// Lists that take a moment, so they are only made when somebody looks.
#[tauri::command]
pub async fn deeper(app: AppHandle, path: String, inside: Vec<u32>, what: Deeper) -> Answer<Found> {
    aside(app, move |app| {
        let file = local(&path)?;
        let _turn = Turn::wait(&app.analyses)?;
        let reader = Reader::new()?;
        let gap = |is_whole: bool| if is_whole { vec![] } else { vec!["There are more than are shown".to_owned()] };
        let (name, count, gaps, kept) = match what {
            Deeper::Texts => { let (all, is_whole) = reader.texts(file, &inside)?; ("texts", all.len(), gap(is_whole), Kept::Texts(all)) }
            Deeper::Functions => { let mut code = reader.functions(file, &inside)?; let gaps = std::mem::take(&mut code.gaps); ("functions", code.functions.len(), gaps, Kept::Functions(Program::new(code)?)) }
            Deeper::Rows => { let (all, is_whole) = reader.lines(file, &inside)?; ("rows", all.len(), gap(is_whole), Kept::Rows(all)) }
        };
        let source = format!("{name}:{}", source(&path, &inside));
        app.results.keep(&source, kept);
        Ok(Found { source, count, gaps })
    })
    .await
}

/// Works with the code of a program that was taken apart before.
async fn with_code<T: Send + 'static>(app: AppHandle, source: String, job: impl FnOnce(&App, &Program) -> io::Result<T> + Send + 'static) -> Answer<T> {
    aside(app, move |app| if let Kept::Functions(program) = &*app.results.need(&source)? { job(app, program) } else { Err(io::Error::other("There is no such list")) }).await
}

/// Takes some instructions out of the file.
fn reading<'a>(app: &'a App, path: &'a str, inside: &'a [u32]) -> impl FnOnce(Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>> + 'a {
    move |wanted| {
        let _turn = Turn::wait(&app.analyses)?;
        Reader::new()?.part(local(path)?, inside, wanted)
    }
}

/// Some rows of the whole code.
#[tauri::command]
pub async fn code_rows(app: AppHandle, path: String, inside: Vec<u32>, source: String, only: Only, start: u64, count: u32) -> Answer<CodeRows> {
    with_code(app, source, move |app, program| program.rows(&only, start, count, reading(app, &path, &inside))).await
}

/// Where a function or an address is in it.
#[tauri::command]
pub async fn code_find(app: AppHandle, path: String, inside: Vec<u32>, source: String, only: Only, text: String, after: Option<u64>) -> Answer<Option<CodePlace>> {
    with_code(app, source, move |app, program| program.find(&only, &text, after, reading(app, &path, &inside))).await
}

#[tauri::command]
pub async fn code_ties(app: AppHandle, source: String, function: u32) -> Answer<Option<Ties>> {
    with_code(app, source, move |_, program| Ok(program.ties(function))).await
}

/// Where functions are drawn, as many as fit into one part.
#[tauri::command]
pub async fn code_sheet(app: AppHandle, source: String, only: Only, part: Option<u32>, holding: Option<u32>) -> Answer<Sheet> {
    with_code(app, source, move |_, program| Ok(program.sheet(&only, part, holding))).await
}

#[tauri::command]
pub async fn code_drawn(app: AppHandle, source: String, functions: Vec<u32>) -> Answer<Vec<Drawn>> {
    with_code(app, source, move |_, program| Ok(program.drawn(&functions))).await
}

/// The instructions in some boxes of the drawing.
#[tauri::command]
pub async fn code_steps(app: AppHandle, path: String, inside: Vec<u32>, source: String, blocks: Vec<(u32, u32)>) -> Answer<Vec<Vec<Step>>> {
    with_code(app, source, move |app, program| program.steps(&blocks, reading(app, &path, &inside))).await
}

#[derive(serde::Serialize)]
pub struct Bytes {
    /// In base64.
    part: String,
    all: u64,
}

#[tauri::command]
pub async fn bytes(app: AppHandle, path: String, inside: Vec<u32>, from: u64) -> Answer<Bytes> {
    aside(app, move |app| {
        let _turn = Turn::wait(&app.analyses)?;
        let (part, all) = Reader::new()?.bytes(local(&path)?, &inside, from)?;
        Ok(Bytes { part, all })
    })
    .await
}

/// Where these words or bytes come next. "4d 5a" means bytes.
#[tauri::command]
pub async fn find(app: AppHandle, path: String, inside: Vec<u32>, from: u64, text: String) -> Answer<Option<u64>> {
    aside(app, move |app| {
        let _turn = Turn::wait(&app.analyses)?;
        Reader::new()?.find(local(&path)?, &inside, from, &text)
    })
    .await
}

#[derive(serde::Serialize)]
pub struct Compared {
    source: String,
    count: usize,
    /// 0 to 100.
    share: u8,
    gaps: Vec<String>,
}

/// The functions that this program shares with another one.
#[tauri::command]
pub async fn compare(app: AppHandle, path: String, inside: Vec<u32>, other: String) -> Answer<Compared> {
    aside(app, move |app| {
        let _turn = Turn::wait(&app.analyses)?;
        let alike = Reader::new()?.alike(local(&path)?, &inside, local(&other)?)?;
        let source = format!("alike:{}", source(&path, &inside));
        let count = alike.pairs.len();
        app.results.keep(&source, Kept::Alike(alike.pairs));
        Ok(Compared { source, count, share: alike.share, gaps: alike.gaps })
    })
    .await
}
