//! Removes leftovers by moving them into a folder of our own, and puts them back.
//!
//! The plan is written to disk before anything is touched. Files are moved and never copied, so there is exactly one of
//! each at every moment, and an interruption cannot lose one.

use std::{
    collections::BTreeSet,
    fs, io,
    path::{Path, PathBuf},
};

use residue_core::{
    compare::{Change, Kind},
    path,
};
use residue_platform::{files, processes, registry, services::{self, Settings}, system, tasks::{self, Task}};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Setup, places::entries, recording::{Data, Found, Recordings, Way, may_revert, way_for}, store};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Saved {
    Folder { path: String },
    /// `place` is the name of the file in our folder, or a whole path if it is kept on another drive.
    File { path: String, place: String },
    Key { path: String },
    Value { path: String, name: String, kind: u32, bytes: Vec<u8> },
    /// A value that was set back to what it was. `now` is None if it did not exist any more.
    Reverted { path: String, name: String, now: Option<Data>, before: Data },
    /// `values` are the settings that Windows does not ask for when a service is made.
    Service { path: String, name: String, settings: Settings, values: Vec<(String, String, Data)> },
    Task { path: String, task: Task },
}

impl Saved {
    fn title(&self) -> String {
        match self {
            Self::Folder { path } | Self::File { path, .. } | Self::Key { path } | Self::Service { path, .. } | Self::Task { path, .. } => path.clone(),
            Self::Value { path, name, .. } | Self::Reverted { path, name, .. } => format!("{path}\\{name}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Written before the first step. Seen later, it means that Residue was interrupted. Undo works from here too.
    Removing,
    Removed,
    Restored,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    pub path: String,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Removal {
    pub id: String,
    pub recording: String,
    pub at: u64,
    pub state: State,
    pub items: Vec<Saved>,
    /// What stayed where it was, and why.
    pub problems: Vec<Problem>,
}

const PLAN: &str = "removal.json";
const FILES: &str = "files";
/// Files are never copied, so those of another drive are kept there.
const ELSEWHERE: &str = "Residue removed";

fn kept_at(place: &str, kept: &Path) -> String {
    if place.contains(':') { place.to_owned() } else { kept.join(place).to_string_lossy().into_owned() }
}

/// Our folders on other drives, for one removal.
fn elsewhere(removal: &Removal) -> BTreeSet<String> {
    let end = format!(r"\{ELSEWHERE}\{}", removal.id);
    removal.items.iter().filter_map(|item| match item {
        Saved::File { place, .. } if place.contains(':') => path::parent(place).filter(|folder| folder.ends_with(&end)).map(str::to_owned),
        _ => None,
    }).collect()
}

/// Goes away only if nothing is in it.
fn leave(folder: &str) {
    if fs::remove_dir(folder).is_ok() {
        let _ = path::parent(folder).map(fs::remove_dir);
    }
}

pub struct Removals<'a> {
    setup: &'a Setup,
}

fn plain(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "Needs administrator rights, or is in use".to_owned(),
        io::ErrorKind::CrossesDevices => "On another drive".to_owned(),
        io::ErrorKind::DirectoryNotEmpty => "Not empty".to_owned(),
        _ if error.raw_os_error() == Some(32) => "In use".to_owned(),
        _ => error.to_string(),
    }
}

impl<'a> Removals<'a> {
    pub fn new(setup: &'a Setup) -> Self {
        Self { setup }
    }

    fn all(&self) -> PathBuf {
        self.setup.data.join("removed")
    }

    fn folder(&self, id: &str) -> io::Result<PathBuf> {
        if store::is_id(id) { Ok(self.all().join(id)) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "Unknown removal")) }
    }

    pub fn list(&self) -> io::Result<Vec<Removal>> {
        let entries = match fs::read_dir(self.all()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(error),
        };
        let mut found: Vec<Removal> = entries.flatten().filter_map(|entry| store::read_json(&entry.path().join(PLAN)).ok()).collect();
        found.sort_by(|a, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
        Ok(found)
    }

    fn allowed(&self, found: &Found) -> Result<Way, Problem> {
        let refuse = |why: &str| Problem { path: found.change.path.clone(), why: why.to_owned() };
        let way = way_for(found, self.setup).map_err(refuse)?;
        // A link on the way could lead to a completely different place.
        if matches!(found.change.kind, Kind::File | Kind::Folder) && files::has_link(&found.change.path) {
            return Err(refuse("Reached through a link"));
        }
        Ok(way)
    }

    /// Notes everything that is needed to remove it and to put it back.
    fn collect(&self, found: &Found, items: &mut Vec<Saved>) -> Result<(), Problem> {
        let (change, path) = (&found.change, found.change.path.clone());
        let known = items.len();
        match self.allowed(found)? {
            Way::Plain => collect(change, items),
            Way::Service(name) => collect_service(&path, name, items),
            Way::Task(name) => match tasks::get(&name) {
                Ok(task) => { items.push(Saved::Task { path, task }); Ok(()) }
                Err(_) if registry::look(&path).is_ok_and(|key| key.is_none()) => Ok(()),
                Err(error) => Err(error),
            },
            Way::Entry(entry) => collect_entry(&path, &entry, items),
        }
        .map_err(|error| {
            // All of it or nothing.
            items.truncate(known);
            Problem { path: change.path.clone(), why: plain(&error) }
        })
    }

    /// A running app would keep half of its files. Residue closes nothing by itself, except services that are to be removed.
    fn is_closed(&self, chosen: &[&Found]) -> io::Result<()> {
        let folders: Vec<&str> = chosen.iter().filter(|found| found.change.kind == Kind::Folder && way_for(found, self.setup).is_ok()).map(|found| found.change.path.as_str()).collect();
        let stopping: Vec<String> = chosen.iter().filter(|found| matches!(way_for(found, self.setup), Ok(Way::Service(_)))).filter_map(|found| registry::text(&found.change.path, "ImagePath")).map(|command| command.to_lowercase()).collect();
        let mut open: Vec<String> = processes::all()?.into_iter().filter_map(|process| process.path.map(|path| (process.name, path)))
            .filter(|(_, path)| folders.iter().any(|folder| path::is_within(path, folder)) && !stopping.iter().any(|command| command.contains(&path.to_lowercase()))).map(|(name, _)| name).collect();
        open.sort_unstable();
        open.dedup();
        if open.is_empty() { Ok(()) } else { Err(io::Error::other(format!("Close it first: {}", open.join(", ")))) }
    }

    /// Items are named by their place in the recording. A path from outside is never accepted.
    pub fn remove(&self, recording: &str, indexes: &[usize]) -> io::Result<Removal> {
        let recordings = Recordings::new(self.setup);
        if recordings.get(recording)?.sandbox.is_some() {
            return Err(io::Error::other("It happened in the sandbox"));
        }
        let changes = recordings.changes(recording)?;
        let mut chosen: Vec<&Found> = indexes.iter().copied().collect::<BTreeSet<_>>().into_iter().filter_map(|index| changes.get(index)).collect();
        // The last one is removed first. A service has to stop before its files can go, and the app stays in the list of Windows until the end.
        chosen.sort_by_key(|found| match way_for(found, self.setup) {
            Ok(Way::Service(_) | Way::Task(_)) => 2,
            _ if found.change.path.to_lowercase().contains(r"\currentversion\uninstall\") => 0,
            _ => 1,
        });
        self.is_closed(&chosen)?;
        let (mut items, mut problems) = (Vec::new(), Vec::new());
        for found in chosen {
            let change = &found.change;
            if let Some(before) = found.before.clone().filter(|_| may_revert(change, self.setup)) {
                let name = change.value.clone().unwrap_or_default();
                match registry::get(&change.path, &name) {
                    Ok(now) => items.push(Saved::Reverted { path: change.path.clone(), name, now: now.map(|data| Data { kind: data.kind, bytes: data.bytes }), before }),
                    Err(error) => problems.push(Problem { path: change.path.clone(), why: plain(&error) }),
                }
                continue;
            }
            if let Err(problem) = self.collect(found, &mut items) {
                problems.push(problem);
            }
        }
        let id = store::new_folder(&self.all())?;
        let home = self.setup.data.to_string_lossy().get(..2).map(str::to_lowercase);
        for (number, item) in items.iter_mut().enumerate() {
            if let Saved::File { path, place } = item {
                let drive = path.get(..2).unwrap_or_default();
                *place = if Some(drive.to_lowercase()) == home { number.to_string() } else { format!(r"{drive}\{ELSEWHERE}\{id}\{number}") };
            }
        }
        let folder = self.folder(&id)?;
        fs::create_dir(folder.join(FILES))?;
        let mut removal = Removal { id, recording: recording.to_owned(), at: store::now(), state: State::Removing, items, problems };
        store::write_json(&folder.join(PLAN), &removal)?;
        for folder in elsewhere(&removal) {
            // Without it, each file says why it had to stay.
            let _ = fs::create_dir_all(folder);
        }
        take_away(&removal.items, &folder.join(FILES), &mut removal.problems);
        removal.state = State::Removed;
        tell_about_path(&removal.items);
        store::write_json(&folder.join(PLAN), &removal)?;
        Ok(removal)
    }

    /// Puts everything back. Something that exists again in the meantime is newer and stays as it is.
    pub fn restore(&self, id: &str) -> io::Result<Removal> {
        let folder = self.folder(id)?;
        let mut removal: Removal = store::read_json(&folder.join(PLAN))?;
        removal.problems.clear();
        for item in &removal.items {
            if let Err(error) = put_back(item, &folder.join(FILES)) {
                removal.problems.push(Problem { path: item.title(), why: plain(&error) });
            }
        }
        tell_about_path(&removal.items);
        if removal.problems.is_empty() {
            removal.state = State::Restored;
            elsewhere(&removal).iter().for_each(|folder| leave(folder));
        }
        store::write_json(&folder.join(PLAN), &removal)?;
        Ok(removal)
    }

    /// Deletes the kept files for good. Only our own folder is touched.
    pub fn discard(&self, id: &str) -> io::Result<()> {
        let folder = self.folder(id)?;
        if let Ok(removal) = store::read_json::<Removal>(&folder.join(PLAN)) {
            for other in elsewhere(&removal) {
                match fs::remove_dir_all(&other) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => leave(&other),
                }
                let _ = path::parent(&other).map(fs::remove_dir);
            }
        }
        fs::remove_dir_all(folder)
    }
}

/// Lists everything that belongs to a change, from the outside in.
fn collect(change: &Change, items: &mut Vec<Saved>) -> io::Result<()> {
    match change.kind {
        Kind::File if files::exists(&change.path) => items.push(Saved::File { path: change.path.clone(), place: String::new() }),
        Kind::Folder if files::exists(&change.path) => collect_folder(&change.path, items)?,
        Kind::Key => collect_key(&change.path, items)?,
        Kind::Value => {
            let name = change.value.clone().unwrap_or_default();
            if let Some(data) = registry::get(&change.path, &name)? {
                items.push(Saved::Value { path: change.path.clone(), name, kind: data.kind, bytes: data.bytes });
            }
        }
        _ => {}
    }
    Ok(())
}

/// Services have values and keys of their own. Windows itself makes the rest.
fn collect_service(path: &str, name: String, items: &mut Vec<Saved>) -> io::Result<()> {
    fn visit(path: &str, below: &str, values: &mut Vec<(String, String, Data)>) -> io::Result<()> {
        const MADE: [&str; 9] = ["Type", "Start", "ErrorControl", "ImagePath", "DisplayName", "Group", "DependOnService", "DependOnGroup", "ObjectName"];
        let key = if below.is_empty() { path.to_owned() } else { format!("{path}\\{below}") };
        let Some((found, children)) = registry::look(&key)? else { return Ok(()) };
        for value in found.into_iter().filter(|value| !below.is_empty() || !MADE.iter().any(|made| made.eq_ignore_ascii_case(&value.name))) {
            if let Some(data) = registry::get(&key, &value.name)? {
                values.push((below.to_owned(), value.name, Data { kind: data.kind, bytes: data.bytes }));
            }
        }
        for child in children.into_iter().filter(|child| !below.is_empty() || !["Security", "Enum"].iter().any(|made| made.eq_ignore_ascii_case(child))) {
            visit(path, &if below.is_empty() { child } else { format!("{below}\\{child}") }, values)?;
        }
        Ok(())
    }
    if let Some(settings) = services::settings(&name)? {
        let mut values = Vec::new();
        visit(path, "", &mut values)?;
        items.push(Saved::Service { path: path.to_owned(), name, settings, values });
    }
    Ok(())
}

/// The PATH as it is right now, without this one folder. Everything else in it stays as it is written.
fn collect_entry(key: &str, entry: &str, items: &mut Vec<Saved>) -> io::Result<()> {
    let without = |text: &str| registry::text_data(&text.split(';').filter(|other| !path::same(other.trim(), entry)).collect::<Vec<_>>().join(";")).bytes;
    // Two folders of the same app are one change. Otherwise the second would not find what the first has left.
    if let Some(Saved::Reverted { before, .. }) = items.iter_mut().find(|item| matches!(item, Saved::Reverted { path, name, .. } if path == key && name == "Path")) {
        before.bytes = without(&registry::from_units(&before.bytes));
        return Ok(());
    }
    if let Some(now) = registry::get(key, "Path")?.filter(|_| entries(key).iter().any(|other| path::same(other, entry))) {
        let before = Data { kind: now.kind, bytes: without(&registry::from_units(&now.bytes)) };
        items.push(Saved::Reverted { path: key.to_owned(), name: "Path".into(), now: Some(Data { kind: now.kind, bytes: now.bytes }), before });
    }
    Ok(())
}

fn tell_about_path(items: &[Saved]) {
    if items.iter().any(|item| matches!(item, Saved::Reverted { path, .. } if path::name(path) == "Environment")) {
        system::path_has_changed();
    }
}

fn collect_folder(path: &str, items: &mut Vec<Saved>) -> io::Result<()> {
    items.push(Saved::Folder { path: path.to_owned() });
    for (entry, is_link) in files::look(path)? {
        let below = format!("{path}\\{}", entry.name);
        if is_link {
            return Err(io::Error::other(format!("Contains a link: {}", entry.name)));
        }
        if entry.is_folder {
            collect_folder(&below, items)?;
        } else {
            items.push(Saved::File { path: below, place: String::new() });
        }
    }
    Ok(())
}

fn collect_key(path: &str, items: &mut Vec<Saved>) -> io::Result<()> {
    let Some((values, children)) = registry::look(path)? else { return Ok(()) };
    items.push(Saved::Key { path: path.to_owned() });
    for value in values {
        if let Some(data) = registry::get(path, &value.name)? {
            items.push(Saved::Value { path: path.to_owned(), name: value.name, kind: data.kind, bytes: data.bytes });
        }
    }
    for child in children {
        collect_key(&format!("{path}\\{child}"), items)?;
    }
    Ok(())
}

fn take_away(items: &[Saved], kept: &Path, problems: &mut Vec<Problem>) {
    // From the inside out: a folder or key can only go once it is empty.
    for item in items.iter().rev() {
        let result = match item {
            Saved::File { path, place } => files::move_file(path, &kept_at(place, kept)),
            Saved::Folder { path } => fs::remove_dir(files::long(path)),
            Saved::Value { path, name, kind, bytes } => match registry::get(path, name) {
                Ok(Some(data)) if data.kind != *kind || data.bytes != *bytes => Err(io::Error::other("Changed in the meantime")),
                Ok(Some(_)) => registry::remove_value(path, name),
                Ok(None) => Ok(()),
                Err(error) => Err(error),
            },
            Saved::Key { path } => registry::remove_empty_key(path),
            Saved::Reverted { path, name, now, before } => if_unchanged(path, name, now.as_ref()).and_then(|()| registry::put(path, name, &plain_data(before))),
            Saved::Service { name, .. } => services::remove(name),
            Saved::Task { task, .. } => tasks::remove(&task.path),
        };
        if let Err(error) = result
            && error.kind() != io::ErrorKind::NotFound
        {
            problems.push(Problem { path: item.title(), why: plain(&error) });
        }
    }
}

fn plain_data(data: &Data) -> registry::Data {
    registry::Data { kind: data.kind, bytes: data.bytes.clone() }
}

fn if_unchanged(path: &str, name: &str, expected: Option<&Data>) -> io::Result<()> {
    if registry::get(path, name)? == expected.map(plain_data) { Ok(()) } else { Err(io::Error::other("Changed in the meantime")) }
}

fn put_back(item: &Saved, kept: &Path) -> io::Result<()> {
    match item {
        Saved::Folder { path } => match fs::create_dir(files::long(path)) {
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists => Err(error),
            _ => Ok(()),
        },
        Saved::File { path, place } => {
            let place = kept_at(place, kept);
            // Not in our folder means that it was never moved.
            if files::exists(&place) { files::move_file(&place, path) } else { Ok(()) }
        }
        Saved::Key { path } => registry::put_key(path),
        Saved::Service { path, name, settings, values } => match services::settings(name)? {
            Some(now) if now == *settings => Ok(()),
            Some(_) => Err(io::Error::other("Exists again with other settings")),
            None => {
                services::create(name, settings)?;
                values.iter().try_for_each(|(below, name, data)| registry::put(&if below.is_empty() { path.clone() } else { format!("{path}\\{below}") }, name, &plain_data(data)))
            }
        },
        Saved::Task { task, .. } => match tasks::get(&task.path) {
            Ok(now) if now.definition == task.definition => Ok(()),
            Ok(_) => Err(io::Error::other("Exists again with other settings")),
            Err(_) => tasks::create(task),
        },
        // Not what we wrote means that it was never reverted, or that somebody changed it since.
        Saved::Reverted { path, name, now, before } => match (registry::get(path, name)?, now) {
            (Some(data), Some(now)) if data == plain_data(now) => Ok(()),
            (None, None) => Ok(()),
            (Some(data), Some(now)) if data == plain_data(before) => registry::put(path, name, &plain_data(now)),
            (Some(data), None) if data == plain_data(before) => registry::remove_value(path, name),
            _ => Err(io::Error::other("Changed in the meantime")),
        },
        Saved::Value { path, name, kind, bytes } => match registry::get(path, name)? {
            Some(data) if data.kind == *kind && data.bytes == *bytes => Ok(()),
            Some(_) => Err(io::Error::other("Exists again with other content")),
            None => registry::put(path, name, &registry::Data { kind: *kind, bytes: bytes.clone() }),
        },
    }
}

/// What the window needs to know about a removal. The saved registry data stays here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub recording: String,
    pub at: u64,
    pub state: State,
    pub files: usize,
    pub values: usize,
    pub problems: Vec<Problem>,
}

impl From<&Removal> for Summary {
    fn from(removal: &Removal) -> Self {
        Self {
            id: removal.id.clone(),
            recording: removal.recording.clone(),
            at: removal.at,
            state: removal.state,
            files: removal.items.iter().filter(|item| matches!(item, Saved::File { .. })).count(),
            values: removal.items.iter().filter(|item| matches!(item, Saved::Value { .. } | Saved::Reverted { .. })).count(),
            problems: removal.problems.clone(),
        }
    }
}
