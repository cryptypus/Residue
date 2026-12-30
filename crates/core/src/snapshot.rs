//! The state of a PC at one moment: which files and registry values exist, and enough to notice a change.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub is_folder: bool,
    pub size: u64,
    /// Windows file time. Together with the size it shows whether a file changed.
    pub modified: u64,
}

/// One folder and what is directly inside it. Keeping the path once per folder saves most of the memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub path: String,
    pub entries: Vec<FileEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Value {
    pub name: String,
    pub kind: u32,
    pub fingerprint: u64,
    /// Small data, kept only until the recording is finished. Without it a changed value could not be reverted.
    pub data: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    /// Starts with HKLM or HKCU.
    pub path: String,
    pub values: Vec<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub folders: Vec<Folder>,
    pub keys: Vec<Key>,
    /// Places this account may not read. A difference there must never look like "nothing changed".
    pub unreadable: Vec<String>,
}

impl Snapshot {
    /// Orders everything, so two snapshots can be compared in one pass.
    pub fn sort(&mut self) {
        self.folders.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        for folder in &mut self.folders {
            folder.entries.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        }
        self.keys.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        for key in &mut self.keys {
            key.values.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        }
        self.unreadable.sort_unstable();
    }

    pub fn file_count(&self) -> usize {
        self.folders.iter().map(|folder| folder.entries.len()).sum()
    }

    pub fn value_count(&self) -> usize {
        self.keys.iter().map(|key| key.values.len()).sum()
    }
}
