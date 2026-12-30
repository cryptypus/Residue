//! Decides whose a change is: the installer's, or something else that happened at the same time.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    activity::Activity,
    compare::{Change, Kind, What},
    path,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Owner {
    /// It appeared in a new place of its own, or carries the name of one that did.
    Program,
    /// It happened inside something that was already there. Usually another app at work.
    Unsure,
    /// Windows and running apps do this all day.
    Background,
}

/// Places where every program puts something of its own. A new thing directly inside one is a new home.
pub struct Shelves(Vec<String>);

/// Below the user's and the PC's part of the registry.
const KEY_SHELVES: [&str; 11] = [
    r"SOFTWARE", r"SOFTWARE\WOW6432Node", r"SOFTWARE\Classes", r"SOFTWARE\Classes\Applications", r"SOFTWARE\Classes\CLSID",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall", r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths", r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Schedule\TaskCache\Tree", r"SYSTEM\CurrentControlSet\Services",
];

impl Shelves {
    /// `folders` are the places where installers put files.
    pub fn new(folders: impl IntoIterator<Item = String>) -> Self {
        let mut all: Vec<String> = Vec::new();
        for folder in folders {
            for below in ["", r"\Programs", r"\Microsoft\Windows\Start Menu\Programs", r"\Microsoft\Windows\Start Menu\Programs\Startup"] {
                all.push(format!("{folder}{below}"));
            }
        }
        for root in ["HKLM", "HKCU"] {
            all.extend(KEY_SHELVES.iter().map(|shelf| format!("{root}\\{shelf}")));
        }
        Self(all)
    }

    /// True for a shelf and for everything that has a shelf inside, such as `C:\Users`.
    pub fn is_inside(&self, place: &str) -> bool {
        self.0.iter().any(|shelf| path::is_within(shelf, place))
    }

    pub fn holds(&self, place: &str) -> bool {
        self.0.iter().any(|shelf| path::same(shelf, place))
    }
}

const NOISE: [&str; 34] = [
    r"\AppData\Local\Temp\", r"\Windows\Temp\", r"\INetCache\", r"\WebCache\", r"\CrashDumps\", r"\Crashpad\", r"\GPUCache\", r"\Code Cache\", r"\DXCache\",
    r"\ConnectedDevicesPlatform\", r"\Microsoft\Windows\Recent\", r"\Microsoft\Windows\Explorer\", r"\Microsoft\TokenBroker\", r"\Microsoft\Windows Defender\", r"\ProgramData\Microsoft\Diagnosis\",
    r"\CurrentVersion\Explorer\", r"\CurrentVersion\CloudStore\", r"\Local Settings\Software\Microsoft\", r"\Services\bam\", r"\Services\VSS\Diag", r"\Services\W32Time\", r"\CurrentVersion\Search\",
    r"\ntuser.dat", r"\Microsoft\EdgeUpdate\", r"\Microsoft\Windows\AppRepository\", r"\Packages\MicrosoftWindows.", r"\CurrentVersion\AppModel\", r"\CurrentVersion\Notifications\", r"\CurrentVersion\RunNotification\",
    r"\CurrentVersion\SoftwareProtectionPlatform\", r"\CurrentVersion\Component Based Servicing\", r"\CurrentVersion\VFUProvider\", r"\Windows\UsrClass.dat", r"\Services\SharedAccess\Epoch",
];
/// Tasks are run all the time, which is written down here. A new one is no noise.
const TASKS: &str = r"\taskcache\tasks\";

/// Names that belong to everybody say nothing about who made a change.
const COMMON: [&str; 14] = ["app", "apps", "bin", "cache", "common", "config", "data", "files", "logs", "microsoft", "program", "programs", "setup", "windows"];

fn is_noise(change: &Change) -> bool {
    let place = format!("{}\\", change.path).to_lowercase();
    NOISE.iter().any(|noise| place.contains(&noise.to_lowercase())) || change.what == What::Changed && place.contains(TASKS)
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| word.len() >= 4 && word.chars().any(char::is_alphabetic)).map(str::to_lowercase)
}

/// Gives every change an owner, in the same order.
pub fn sort_out(changes: &[Change], shelves: &Shelves) -> Vec<Owner> {
    let is_home = |change: &Change| {
        change.what == What::Added
            && match change.kind {
                Kind::Value => shelves.holds(&change.path),
                _ => path::parent(&change.path).is_some_and(|parent| shelves.holds(parent)),
            }
    };
    let title = |change: &Change| change.value.clone().filter(|_| change.kind == Kind::Value).unwrap_or_else(|| path::name(&change.path).to_owned());

    let names: HashSet<String> = changes.iter().filter(|change| !is_noise(change) && is_home(change)).flat_map(|change| words(&title(change)).collect::<Vec<_>>())
        .filter(|word| !COMMON.contains(&word.as_str())).collect();
    changes
        .iter()
        .map(|change| {
            if is_noise(change) {
                Owner::Background
            } else if is_home(change) || (change.what == What::Added && words(&title(change)).any(|word| names.contains(&word))) {
                Owner::Program
            } else {
                Owner::Unsure
            }
        })
        .collect()
}

/// For a machine that ran one file only. Whatever that file was seen doing is its own, even in the noisiest place. Windows works there too, and that stays noise.
pub fn confirm_all(changes: &[Change], owners: &mut [Owner], activity: &Activity) {
    let mut seen: HashSet<String> = activity.files.iter().filter(|file| file.is_new || file.is_deleted || file.written > 0).map(|file| file.path.to_lowercase()).collect();
    for key in &activity.keys {
        if key.is_new || key.is_deleted {
            seen.insert(key.path.to_lowercase());
        }
        seen.extend(key.changed.iter().map(|value| format!(r"{}\{value}", key.path).to_lowercase()));
    }
    for (change, owner) in changes.iter().zip(owners) {
        let place = match change.value.as_deref() {
            Some("") => format!(r"{}\(default)", change.path),
            Some(value) => format!(r"{}\{value}", change.path),
            None => change.path.clone(),
        };
        if seen.contains(&place.to_lowercase()) {
            *owner = Owner::Program;
        }
    }
}

/// What the installer was seen making is its own, wherever it is. Only new things: something it only changed belonged to somebody before.
pub fn confirm(changes: &[Change], owners: &mut [Owner], activity: &Activity) {
    let made: HashSet<String> = activity.files.iter().filter(|file| file.is_new || file.written > 0).map(|file| file.path.to_lowercase())
        .chain(activity.keys.iter().filter(|key| key.is_new).map(|key| key.path.to_lowercase())).collect();
    let set: HashSet<(String, String)> = activity.keys.iter().flat_map(|key| key.changed.iter().map(|value| (key.path.to_lowercase(), value.to_lowercase()))).collect();
    for (change, owner) in changes.iter().zip(owners) {
        if *owner != Owner::Unsure || change.what != What::Added {
            continue;
        }
        let path = change.path.to_lowercase();
        let is_made = match &change.value {
            Some(value) => set.contains(&(path, if value.is_empty() { "(default)".to_owned() } else { value.to_lowercase() })),
            None => made.contains(&path),
        };
        if is_made {
            *owner = Owner::Program;
        }
    }
}
