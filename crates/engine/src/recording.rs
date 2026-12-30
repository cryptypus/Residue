//! A recording goes from "started" to "finished". Only the list of changes is kept, not the state of the whole PC.

use std::{collections::HashMap, fs, io, path::PathBuf};

use residue_core::{
    activity::Activity,
    compare::{Change, Kind, What, compare},
    guard::{Verdict, judge, judge_entry},
    owner::{Owner, sort_out},
    snapshot::Snapshot,
};
use residue_platform::{files, record, registry, tasks};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Setup, places::{Certainty, entries}, plan::Plan, rulebook::Rules, store, timeline::Timeline};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Stage {
    /// The state before is saved. The installer can run now.
    Started,
    Finished,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub id: String,
    pub name: String,
    pub stage: Stage,
    /// Seconds since 1970.
    pub started: u64,
    pub finished: Option<u64>,
    /// Places that could not be read, so something may be missing.
    pub unreadable: usize,
    /// True if the installer was also watched.
    #[serde(default)]
    pub has_activity: bool,
    /// True if this is everything of an app that Residue itself is to uninstall.
    #[serde(default)]
    pub is_by_hand: bool,
    /// True if an app was only watched. Nothing was compared, so there is nothing to remove.
    #[serde(default)]
    pub is_watch: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub note: String,
    /// It did not happen on this PC. Nothing in it is looked for here, and nothing can be removed.
    #[serde(default)]
    pub sandbox: Option<Sandboxed>,
    /// How it is recorded, without the arguments. None if it was done by hand, or before there were plans.
    #[serde(default)]
    pub plan: Option<Plan>,
}

impl Recording {
    fn new(id: String, name: &str, stage: Stage, started: u64) -> Self {
        Self { id, name: shorten(name, 80), stage, started, finished: None, unreadable: 0, has_activity: false, is_by_hand: false, is_watch: false, tags: Vec::new(), note: String::new(), sandbox: None, plan: None }
    }
}

fn shorten(text: &str, most: usize) -> String {
    text.trim().chars().take(most).collect::<String>().trim_end().to_owned()
}

/// What a recording came to, with the rules of that moment. It is kept, because finding out again takes a while.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "Brief")]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    /// Stands for the rules.
    #[ts(skip)]
    pub rules: String,
    /// 0 to 10. Null without a timeline.
    pub score: Option<u8>,
    pub findings: usize,
    /// "T1547.001 Registry Run Keys"
    pub techniques: Vec<String>,
    /// "ransomware", "stealer" and the like, from the rules that fit.
    #[serde(default)]
    pub labels: Vec<String>,
    #[serde(default)]
    pub families: Vec<String>,
    pub steps: usize,
    pub processes: usize,
    #[ts(type = "number")]
    pub lost: u64,
    #[ts(type = "number")]
    pub seconds: u64,
    /// Bytes on the disk.
    #[ts(type = "number")]
    pub size: u64,
}

/// A recording with what it came to, as far as that is known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(flatten)]
    pub recording: Recording,
    pub summary: Option<Brief>,
}

/// How something ran in the sandbox.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Sandboxed {
    pub file: String,
    pub sha256: String,
    /// "Hyper-V" or "Windows Sandbox"
    pub machine: String,
    /// "Off", "Simulated" or "Real"
    pub network: String,
    pub seconds: u32,
    /// Why it ended.
    pub ended: String,
    /// What was different from the usual, such as "1000 kbit/s".
    #[serde(default)]
    pub settings: Vec<String>,
    /// What is missing.
    pub gaps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    #[serde(flatten)]
    pub change: Change,
    pub owner: Owner,
    /// What a changed or removed value was before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(skip)]
    pub before: Option<Data>,
    /// "Service", "Shortcut", or nothing special.
    #[serde(default)]
    pub role: Option<String>,
    /// How it was found, if it was searched for and not recorded.
    #[serde(default)]
    pub certainty: Option<Certainty>,
    /// Only this folder in a PATH is meant.
    #[serde(default)]
    pub entry: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Data {
    pub kind: u32,
    pub bytes: Vec<u8>,
}

/// A change together with what is true at this moment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub index: usize,
    #[serde(flatten)]
    pub found: Found,
    pub is_still_there: bool,
    /// Why Residue does not remove it. Null when it can.
    pub refused: Option<&'static str>,
    /// True if the old value is known and can be put back.
    pub can_revert: bool,
    /// True if a changed value is what it was before.
    pub is_back: bool,
}

const DETAILS: &str = "recording.json";
const ACTIVITY: &str = "activity.json";
const BEFORE: &str = "before.bin";
const CHANGES: &str = "changes.json";
const BRIEF: &str = "summary.json";

pub struct Recordings<'a> {
    setup: &'a Setup,
}

impl<'a> Recordings<'a> {
    pub fn new(setup: &'a Setup) -> Self {
        Self { setup }
    }

    fn all(&self) -> PathBuf {
        self.setup.data.join("recordings")
    }

    fn folder(&self, id: &str) -> io::Result<PathBuf> {
        if store::is_id(id) { Ok(self.all().join(id)) } else { Err(io::Error::new(io::ErrorKind::InvalidInput, "Unknown recording")) }
    }

    pub fn list(&self) -> io::Result<Vec<Recording>> {
        let entries = match fs::read_dir(self.all()) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
            Err(error) => return Err(error),
        };
        // A folder without details is a start that was interrupted. It is not shown and does no harm.
        let mut found: Vec<Recording> = entries.flatten().filter_map(|entry| store::read_json(&entry.path().join(DETAILS)).ok()).collect();
        found.sort_by(|a, b| (b.started, &b.id).cmp(&(a.started, &a.id)));
        Ok(found)
    }

    pub fn get(&self, id: &str) -> io::Result<Recording> {
        store::read_json(&self.folder(id)?.join(DETAILS))
    }

    /// Reads the PC before the installer runs.
    pub fn start(&self, name: &str) -> io::Result<Recording> {
        let before = record(&self.setup.folders, &self.setup.keys, true);
        let id = store::new_folder(&self.all())?;
        let folder = self.folder(&id)?;
        let packed = lz4_flex::compress_prepend_size(&postcard::to_stdvec(&before).map_err(io::Error::other)?);
        store::write(&folder.join(BEFORE), &packed)?;
        let recording = Recording { unreadable: before.unreadable.len(), ..Recording::new(id, name, Stage::Started, store::now()) };
        store::write_json(&folder.join(DETAILS), &recording)?;
        Ok(recording)
    }

    /// The same with a plan. Without a comparison there is nothing to read first.
    pub fn start_with(&self, name: &str, plan: &Plan) -> io::Result<Recording> {
        let mut recording = if plan.compares {
            self.start(name)?
        } else {
            let id = store::new_folder(&self.all())?;
            Recording { is_watch: true, ..Recording::new(id, name, Stage::Started, store::now()) }
        };
        recording.plan = Some(plan.without_words());
        store::write_json(&self.folder(&recording.id)?.join(DETAILS), &recording)?;
        Ok(recording)
    }

    /// Reads the PC again and keeps what is different.
    /// `timeline` gets what nobody was seen making. `activity` is what was seen live. It says for certain what the installer made.
    pub fn finish(&self, id: &str, activity: Option<&Activity>, timeline: Option<&Timeline>) -> io::Result<Recording> {
        self.finish_without(id, activity, timeline, &[])
    }

    /// The same, but this file was put there by Residue itself.
    pub fn finish_without(&self, id: &str, activity: Option<&Activity>, timeline: Option<&Timeline>, brought: &[String]) -> io::Result<Recording> {
        let folder = self.folder(id)?;
        let mut recording = self.get(id)?;
        if recording.stage == Stage::Finished {
            return Ok(recording);
        }
        if recording.is_watch {
            let Some((activity, timeline)) = activity.zip(timeline) else { return Err(io::Error::other("Residue was closed in the meantime, so nothing was kept. Discard it")) };
            timeline.finish()?;
            store::write_json(&folder.join(ACTIVITY), activity)?;
            store::write_json(&folder.join(CHANGES), &Vec::<Found>::new())?;
            recording = Recording { stage: Stage::Finished, finished: Some(store::now()), has_activity: true, ..recording };
            store::write_json(&folder.join(DETAILS), &recording)?;
            return Ok(recording);
        }
        let packed = fs::read(folder.join(BEFORE))?;
        let before: Snapshot = postcard::from_bytes(&lz4_flex::decompress_size_prepended(&packed).map_err(io::Error::other)?).map_err(io::Error::other)?;
        let after = record(&self.setup.folders, &self.setup.keys, false);
        let own = self.setup.data.to_string_lossy().into_owned();
        let changes: Vec<Change> = compare(&before, &after).into_iter().filter(|change| !residue_core::path::is_within(&change.path, &own) && !brought.iter().any(|path| residue_core::path::same(&change.path, path))).collect();
        let mut owners = sort_out(&changes, &self.setup.shelves());
        let is_boxed = !brought.is_empty();
        if let Some(activity) = activity {
            if is_boxed { residue_core::owner::confirm_all(&changes, &mut owners, activity) } else { residue_core::owner::confirm(&changes, &mut owners, activity) }
            store::write_json(&folder.join(ACTIVITY), activity)?;
            recording.has_activity = true;
            if let Some(timeline) = timeline {
                let own: Vec<Change> = changes.iter().zip(&owners).filter(|(change, owner)| **owner == Owner::Program || **owner == Owner::Unsure && (!is_boxed || change.what == What::Added)).map(|(change, _)| change.clone()).collect();
                timeline.add_found(&own, activity)?;
            }
        }
        if let Some(timeline) = timeline {
            timeline.finish()?;
        }
        let old = |change: &Change| {
            let name = change.value.as_deref().filter(|_| change.what != What::Added)?;
            let key = &before.keys[before.keys.binary_search_by(|key| key.path.as_str().cmp(&change.path)).ok()?];
            let value = key.values.iter().find(|value| value.name == name)?;
            Some(Data { kind: value.kind, bytes: value.data.clone()? })
        };
        let found: Vec<Found> = changes.into_iter().zip(owners).map(|(change, owner)| Found { before: old(&change), change, owner, role: None, certainty: None, entry: None }).collect();
        store::write_json(&folder.join(CHANGES), &found)?;
        recording.stage = Stage::Finished;
        recording.finished = Some(store::now());
        recording.unreadable = after.unreadable.len();
        store::write_json(&folder.join(DETAILS), &recording)?;
        // The state of the whole PC is no longer needed, and it says a lot about its owner.
        let _ = fs::remove_file(folder.join(BEFORE));
        Ok(recording)
    }

    /// Where the timeline of a watched installer is kept.
    pub fn timeline_folder(&self, id: &str) -> io::Result<PathBuf> {
        Ok(self.folder(id)?.join("timeline"))
    }

    pub fn activity(&self, id: &str) -> io::Result<Activity> {
        store::read_json(&self.folder(id)?.join(ACTIVITY))
    }

    /// A finished recording of something that was already installed, from the places it was found in.
    pub fn from_places(&self, name: &str, found: &[Found], is_by_hand: bool) -> io::Result<Recording> {
        let id = store::new_folder(&self.all())?;
        let folder = self.folder(&id)?;
        let now = store::now();
        store::write_json(&folder.join(CHANGES), &found)?;
        let recording = Recording { finished: Some(now), is_by_hand, ..Recording::new(id, name, Stage::Finished, now) };
        store::write_json(&folder.join(DETAILS), &recording)?;
        Ok(recording)
    }

    pub fn changes(&self, id: &str) -> io::Result<Vec<Found>> {
        store::read_json(&self.folder(id)?.join(CHANGES))
    }

    pub fn timeline(&self, id: &str) -> io::Result<Timeline> {
        let folder = self.timeline_folder(id)?;
        if self.get(id)?.sandbox.is_some() { Timeline::open_foreign(&folder) } else { Timeline::open(&folder) }
    }

    /// A folder for something that comes from the sandbox. It is no recording until `settle`.
    pub fn make_room(&self) -> io::Result<(String, PathBuf)> {
        let id = store::new_folder(&self.all())?;
        let folder = self.folder(&id)?;
        Ok((id, folder))
    }

    /// Everything has arrived. `held` is for `Timeline::settle`. What cannot be read is left out, and said.
    pub fn settle(&self, id: &str, name: &str, started: u64, mut about: Sandboxed, held: &HashMap<usize, (PathBuf, &'static str)>) -> io::Result<Recording> {
        let folder = self.folder(id)?;
        let mut check = |is_right: bool, file: &str, what: &str| if !is_right {
            let _ = fs::remove_file(folder.join(file));
            about.gaps.push(format!("{what} could not be read"));
        };
        check(self.changes(id).is_ok(), CHANGES, "Changes");
        let has_activity = self.activity(id).is_ok();
        check(has_activity, ACTIVITY, "The activity");
        if Timeline::settle(&folder.join("timeline"), held).is_err() {
            let _ = fs::remove_dir_all(folder.join("timeline"));
            about.gaps.push("The timeline could not be read".into());
        }
        let recording = Recording { finished: Some(store::now()), has_activity, sandbox: Some(about), ..Recording::new(id.to_owned(), name, Stage::Finished, started) };
        store::write_json(&folder.join(DETAILS), &recording)?;
        Ok(recording)
    }

    /// Keeps a watch that has ended.
    pub fn keep_watch(&self, name: &str, activity: &Activity, timeline: &Timeline) -> io::Result<Recording> {
        let (id, folder) = self.make_room()?;
        let kept = (|| {
            timeline.copy(&folder.join("timeline"))?;
            store::write_json(&folder.join(ACTIVITY), activity)?;
            store::write_json(&folder.join(CHANGES), &Vec::<Found>::new())?;
            let now = store::now();
            let recording = Recording { finished: Some(now), has_activity: true, is_watch: true, ..Recording::new(id, name, Stage::Finished, now.saturating_sub(activity.seconds.into())) };
            store::write_json(&folder.join(DETAILS), &recording)?;
            Ok(recording)
        })();
        if kept.is_err() {
            // Half of it is of no use, and may have filled the disk.
            let _ = fs::remove_dir_all(folder);
        }
        kept
    }

    /// What the person says about it.
    pub fn describe(&self, id: &str, name: &str, tags: &[String], note: &str) -> io::Result<Recording> {
        const MOST_TAGS: usize = 20;
        let mut recording = self.get(id)?;
        let mut known: Vec<String> = Vec::new();
        for tag in tags.iter().map(|tag| shorten(&tag.replace(['"', ','], " "), 40)).filter(|tag| !tag.is_empty()) {
            if known.len() < MOST_TAGS && !known.iter().any(|other| other.to_lowercase() == tag.to_lowercase()) {
                known.push(tag);
            }
        }
        (recording.tags, recording.note) = (known, shorten(note, 4000));
        if !name.trim().is_empty() {
            recording.name = shorten(name, 80);
        }
        store::write_json(&self.folder(id)?.join(DETAILS), &recording)?;
        Ok(recording)
    }

    /// All of them. Those without a summary need `summarize`.
    pub fn listed(&self, rules: &Rules) -> io::Result<Vec<Listed>> {
        Ok(self.list()?.into_iter().map(|recording| {
            let summary = self.known(&recording, rules);
            Listed { recording, summary }
        }).collect())
    }

    fn known(&self, recording: &Recording, rules: &Rules) -> Option<Brief> {
        store::read_json::<Brief>(&self.folder(&recording.id).ok()?.join(BRIEF)).ok().filter(|summary| summary.rules == rules.stamp && recording.stage == Stage::Finished)
    }

    /// Looks at all of its steps with these rules, unless that was done before.
    pub fn summarize(&self, id: &str, rules: &Rules) -> io::Result<Brief> {
        let (recording, folder) = (self.get(id)?, self.folder(id)?);
        if let Some(known) = self.known(&recording, rules) {
            return Ok(known);
        }
        let mut summary = Brief { rules: rules.stamp.clone(), size: crate::timeline::size_of(&folder), seconds: self.activity(id).map_or(0, |activity| activity.seconds.into()), ..Brief::default() };
        if let Ok(timeline) = self.timeline(id) {
            (summary.steps, summary.processes, summary.lost) = (timeline.len(), timeline.processes().iter().filter(|process| process.id != 0).count(), timeline.lost());
            summary.seconds = summary.seconds.max(timeline.length() / 1_000_000);
            if let Some(found) = timeline.findings(&rules.book) {
                (summary.score, summary.findings) = (Some(found.score), found.findings.len());
                let mut techniques: Vec<String> = found.findings.iter().flat_map(|finding| &finding.techniques).map(|technique| format!("{} {}", technique.id, technique.name).trim_end().to_owned()).collect();
                techniques.sort();
                techniques.dedup();
                summary.techniques = techniques;
                let each = |of: &dyn Fn(&crate::findings::Finding) -> Vec<String>| found.findings.iter().flat_map(of).filter(|text| !text.is_empty()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>();
                (summary.labels, summary.families) = (each(&|finding| finding.labels.clone()), each(&|finding| vec![finding.family.clone()]));
            }
        }
        if recording.stage == Stage::Finished {
            store::write_json(&folder.join(BRIEF), &summary)?;
        }
        Ok(summary)
    }

    /// Looks at every change again. After an uninstall, what is still there was left behind.
    pub fn look(&self, id: &str) -> io::Result<Vec<Item>> {
        if self.get(id)?.sandbox.is_some() {
            // The same path on this PC is something else.
            return Ok(self.changes(id).unwrap_or_default().into_iter().enumerate().map(|(index, found)| Item { index, is_still_there: false, refused: Some("It happened in the sandbox"), can_revert: false, is_back: false, found }).collect());
        }
        let items = self.changes(id)?.into_iter().enumerate().map(|(index, found)| {
            let refused = way_for(&found, self.setup).err();
            let is_back = found.before.as_ref().is_some_and(|before| {
                matches!(registry::get(&found.change.path, found.change.value.as_deref().unwrap_or_default()), Ok(Some(now)) if now.kind == before.kind && now.bytes == before.bytes)
            });
            let can_revert = found.before.is_some() && !is_back && may_revert(&found.change, self.setup);
            Item { index, is_still_there: is_there(&found), refused, can_revert, is_back, found }
        });
        Ok(items.collect())
    }

    /// Forgets a recording. What was removed with its help can still be put back.
    pub fn forget(&self, id: &str) -> io::Result<()> {
        fs::remove_dir_all(self.folder(id)?)
    }
}

/// The same places that are never removed are never reverted: they belong to Windows, and it may have changed them itself.
pub(crate) fn may_revert(change: &Change, setup: &Setup) -> bool {
    let as_new = Change { what: What::Added, ..change.clone() };
    change.kind == Kind::Value && change.what != What::Added && judge(&as_new, &setup.windows, |_| false, setup.only_tests) == Verdict::Allowed
}

/// How something can be removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Way {
    /// Moved or deleted, piece by piece.
    Plain,
    Service(String),
    Task(String),
    /// One folder out of a PATH.
    Entry(String),
}

/// The guard decides, and what it cannot know is looked up here. An error says why something stays.
pub(crate) fn way_for(found: &Found, setup: &Setup) -> Result<Way, &'static str> {
    let shelves = setup.shelves();
    if let Some(entry) = &found.entry {
        return match judge_entry(&found.change, entry, &setup.windows, setup.only_tests) {
            Verdict::Allowed => Ok(Way::Entry(entry.clone())),
            Verdict::Refused(why) => Err(why),
            Verdict::Service(_) | Verdict::Task(_) => Err("Unusual path"),
        };
    }
    match judge(&found.change, &setup.windows, |place| shelves.is_inside(place), setup.only_tests) {
        Verdict::Allowed => Ok(Way::Plain),
        Verdict::Refused(why) => Err(why),
        Verdict::Service(name) => {
            let key = &found.change.path;
            let command = registry::text(key, "ImagePath").unwrap_or_default().to_lowercase();
            let windows = format!("{}\\", setup.windows.to_lowercase());
            let account = registry::text(key, "ObjectName").unwrap_or_else(|| "LocalSystem".into()).to_lowercase();
            if registry::number(key, "Type").is_none_or(|kind| kind & 0x0b != 0) {
                Err("Drivers are only shown")
            } else if registry::number(key, "LaunchProtected").is_some_and(|level| level > 0) {
                Err("Protected by Windows")
            } else if command.trim_start_matches(['"', ' ']).starts_with(&windows) || command.contains("svchost") {
                Err("Part of Windows")
            } else if account != "localsystem" && !account.starts_with(r"nt authority\") {
                Err("Its password could not be put back")
            } else {
                Ok(Way::Service(name))
            }
        }
        Verdict::Task(path) => match tasks::get(&path) {
            Ok(task) if task.has_password() => Err("Its password could not be put back"),
            _ => Ok(Way::Task(path)),
        },
    }
}

fn is_there(found: &Found) -> bool {
    let change = &found.change;
    if let Some(entry) = &found.entry {
        return entries(&change.path).iter().any(|other| residue_core::path::same(other, entry));
    }
    match change.kind {
        _ if change.what == What::Removed => false,
        Kind::File | Kind::Folder => files::exists(&change.path),
        Kind::Key => matches!(registry::look(&change.path), Ok(Some(_)) | Err(_)),
        Kind::Value => matches!(registry::get(&change.path, change.value.as_deref().unwrap_or_default()), Ok(Some(_)) | Err(_)),
    }
}
