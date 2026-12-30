//! The only crate that talks to Windows.

pub mod about;
pub mod cage;
pub mod console;
pub mod desktop;
pub mod files;
mod handle;
pub mod icon;
pub mod line;
pub mod memory;
pub mod notify;
pub mod probe;
pub mod processes;
pub mod registry;
pub mod services;
pub mod signature;
pub mod system;
pub mod tasks;
pub mod trace;
pub mod tunnel;

use std::sync::atomic::{AtomicUsize, Ordering};

use residue_core::snapshot::Snapshot;

/// How many files and values were read since the last start. Only for showing that something happens.
pub static PROGRESS: AtomicUsize = AtomicUsize::new(0);

/// Reads everything that installers usually touch. Reads only.
///
/// `with_data` also keeps the data of small registry values.
pub fn record(folders: &[files::Root], keys: &[registry::Root], with_data: bool) -> Snapshot {
    PROGRESS.store(0, Ordering::Relaxed);
    let ((folders, mut unreadable), (keys, more)) = rayon::join(|| files::read(folders), || registry::read(keys, with_data));
    unreadable.extend(more);
    let mut snapshot = Snapshot { folders, keys, unreadable };
    snapshot.sort();
    snapshot
}
