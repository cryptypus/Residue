//! Keeps recordings, removes leftovers and puts them back.

pub mod apps;
pub mod asking;
mod collector;
pub mod clues;
pub mod comparing;
pub mod disassembly;
pub mod findings;
pub mod fitness;
mod flow;
pub mod graph;
pub mod lists;
pub mod memory;
pub mod menu;
pub mod package;
pub mod places;
pub mod plan;
pub mod reader;
pub mod recording;
pub mod removal;
pub mod replay;
pub mod report;
pub mod rulebook;
pub mod sandboxed;
mod search;
pub mod store;
pub mod timeline;
pub mod watching;

use std::{env, path::PathBuf};

use residue_core::owner::Shelves;
use residue_platform::{files, registry};

/// True in every build except the one for the installer.
pub const ONLY_TESTS: bool = !cfg!(feature = "real");

/// Where to look and where to keep things. Tests use a small place of their own.
pub struct Setup {
    pub data: PathBuf,
    pub windows: String,
    pub folders: Vec<files::Root>,
    pub keys: Vec<registry::Root>,
    pub only_tests: bool,
}

impl Setup {
    pub fn for_this_pc() -> Option<Self> {
        let data = if ONLY_TESTS { env::var_os("RESIDUE_DATA").map(PathBuf::from) } else { None };
        // Tests of the whole app look at a small place instead of the whole PC.
        if let Some(place) = env::var_os("RESIDUE_PLACE").filter(|_| ONLY_TESTS).map(PathBuf::from) {
            let name = place.file_name()?.to_string_lossy().into_owned();
            return Some(Self {
                data: place.join("data"),
                windows: env::var("SystemRoot").unwrap_or_default(),
                folders: vec![files::Root { path: place.join("Apps").to_string_lossy().into_owned(), depth: usize::MAX }],
                keys: vec![registry::Root { path: format!(r"HKCU\Software\{name}") }],
                only_tests: true,
            });
        }
        #[cfg(windows)]
        let data = data.or_else(|| Some(PathBuf::from(env::var_os("LOCALAPPDATA")?).join("Residue")))?;
        #[cfg(target_os = "macos")]
        let data = data.or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join("Library/Application Support/Residue")))?;
        #[cfg(all(not(windows), not(target_os = "macos")))]
        let data = data.or_else(|| {
            env::var_os("XDG_DATA_HOME")
                .map(|dir| PathBuf::from(dir).join("Residue"))
                .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share/Residue")))
        })?;
        #[cfg(windows)]
        let windows = env::var("SystemRoot").ok()?;
        #[cfg(not(windows))]
        let windows = String::new();
        Some(Self {
            data,
            windows,
            folders: files::usual_roots(),
            keys: registry::usual_roots(),
            only_tests: ONLY_TESTS,
        })
    }

    pub fn shelves(&self) -> Shelves {
        Shelves::new(self.folders.iter().map(|root| root.path.trim_end_matches('\\').to_owned()))
    }
}
