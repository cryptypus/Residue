//! Finds what is different between two snapshots.

use std::{cmp::Ordering, collections::HashSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    path,
    snapshot::{Folder, Key, Snapshot},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    File,
    Folder,
    Key,
    Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Added,
    Changed,
    Removed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub kind: Kind,
    pub what: What,
    /// The file, folder or key. For a value, the key it is in.
    pub path: String,
    /// Only for a value. The unnamed value of a key has an empty name.
    pub value: Option<String>,
    /// Files or values inside a new or removed folder or key. They are counted here and not listed one by one.
    pub contents: usize,
    pub bytes: u64,
}

/// A new folder is one change, however much is in it. The same goes for a new key.
pub fn compare(before: &Snapshot, after: &Snapshot) -> Vec<Change> {
    // A place that could not be read on one side says nothing. "Could not look" must never become "was added".
    let unreadable: HashSet<&str> = before.unreadable.iter().chain(&after.unreadable).map(String::as_str).collect();
    let mut changes = Vec::new();
    files(&before.folders, &after.folders, &unreadable, &mut changes);
    keys(&before.keys, &after.keys, &unreadable, &mut changes);
    changes
}

enum Side<'a, T> {
    Before(&'a T),
    After(&'a T),
    Both(&'a T, &'a T),
}

/// Walks through two ordered lists together.
fn pairs<'a, T>(before: &'a [T], after: &'a [T], name: impl Fn(&T) -> &str, mut visit: impl FnMut(Side<'a, T>)) {
    let (mut b, mut a) = (0, 0);
    loop {
        match (before.get(b), after.get(a)) {
            (None, None) => return,
            (Some(old), None) => {
                visit(Side::Before(old));
                b += 1;
            }
            (None, Some(new)) => {
                visit(Side::After(new));
                a += 1;
            }
            (Some(old), Some(new)) => match name(old).cmp(name(new)) {
                Ordering::Less => {
                    visit(Side::Before(old));
                    b += 1;
                }
                Ordering::Greater => {
                    visit(Side::After(new));
                    a += 1;
                }
                Ordering::Equal => {
                    visit(Side::Both(old, new));
                    b += 1;
                    a += 1;
                }
            },
        }
    }
}

/// Everything below a new or removed place is added to the change of that place.
struct Tops {
    what: What,
    kind: Kind,
    found: Vec<Change>,
}

impl Tops {
    fn new(what: What, kind: Kind) -> Self {
        Self { what, kind, found: Vec::new() }
    }

    /// Places arrive in any order, so each one is first kept on its own.
    fn add(&mut self, path: &str, contents: usize, bytes: u64) {
        self.found.push(Change { kind: self.kind, what: self.what, path: path.to_owned(), value: None, contents, bytes });
    }

    fn finish(mut self, changes: &mut Vec<Change>) {
        self.found.sort_by_cached_key(|change| change.path.split('\\').map(str::to_owned).collect::<Vec<_>>());
        let mut top: Option<Change> = None;
        for change in self.found {
            match &mut top {
                Some(top) if path::is_within(&change.path, &top.path) => {
                    top.contents += change.contents;
                    top.bytes += change.bytes;
                }
                _ => changes.extend(top.replace(change)),
            }
        }
        changes.extend(top);
    }
}

fn files(before: &[Folder], after: &[Folder], unreadable: &HashSet<&str>, changes: &mut Vec<Change>) {
    let (mut added, mut removed) = (Tops::new(What::Added, Kind::Folder), Tops::new(What::Removed, Kind::Folder));
    let count = |tops: &mut Tops, folder: &Folder| {
        let files = folder.entries.iter().filter(|entry| !entry.is_folder);
        tops.add(&folder.path, files.clone().count(), files.map(|file| file.size).sum());
    };
    pairs(before, after, |folder| &folder.path, |side| match side {
        Side::Before(folder) if !unreadable.contains(folder.path.as_str()) => count(&mut removed, folder),
        Side::After(folder) if !unreadable.contains(folder.path.as_str()) => count(&mut added, folder),
        Side::Both(old, new) => pairs(&old.entries, &new.entries, |file| &file.name, |side| {
            let (what, file) = match side {
                Side::Before(file) => (What::Removed, file),
                Side::After(file) => (What::Added, file),
                Side::Both(old, new) if old != new => (What::Changed, new),
                Side::Both(..) => return,
            };
            // Folders are counted through their own contents.
            if !file.is_folder {
                changes.push(Change { kind: Kind::File, what, path: format!("{}\\{}", new.path, file.name), value: None, contents: 0, bytes: file.size });
            }
        }),
        _ => {}
    });
    added.finish(changes);
    removed.finish(changes);
}

fn keys(before: &[Key], after: &[Key], unreadable: &HashSet<&str>, changes: &mut Vec<Change>) {
    let (mut added, mut removed) = (Tops::new(What::Added, Kind::Key), Tops::new(What::Removed, Kind::Key));
    pairs(before, after, |key| &key.path, |side| match side {
        Side::Before(key) if !unreadable.contains(key.path.as_str()) => removed.add(&key.path, key.values.len(), 0),
        Side::After(key) if !unreadable.contains(key.path.as_str()) => added.add(&key.path, key.values.len(), 0),
        Side::Both(old, new) => pairs(&old.values, &new.values, |value| &value.name, |side| {
            let (what, value) = match side {
                Side::Before(value) => (What::Removed, value),
                Side::After(value) => (What::Added, value),
                Side::Both(old, new) if (old.kind, old.fingerprint) != (new.kind, new.fingerprint) => (What::Changed, new),
                Side::Both(..) => return,
            };
            changes.push(Change { kind: Kind::Value, what, path: new.path.clone(), value: Some(value.name.clone()), contents: 0, bytes: 0 });
        }),
        _ => {}
    });
    added.finish(changes);
    removed.finish(changes);
}
