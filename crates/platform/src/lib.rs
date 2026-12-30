//! The only crate that talks to the operating system.

#[cfg(windows)]
pub mod about;
#[cfg(windows)]
pub mod cage;
#[cfg(windows)]
pub mod console;
#[cfg(windows)]
pub mod desktop;
#[cfg(windows)]
pub mod files;
#[cfg(windows)]
mod handle;
#[cfg(windows)]
pub mod icon;
#[cfg(windows)]
pub mod line;
#[cfg(windows)]
pub mod memory;
#[cfg(windows)]
pub mod notify;
#[cfg(windows)]
pub mod probe;
#[cfg(windows)]
pub mod processes;
#[cfg(windows)]
pub mod registry;
#[cfg(windows)]
pub mod services;
#[cfg(windows)]
pub mod signature;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod tasks;
#[cfg(windows)]
pub mod trace;
#[cfg(windows)]
pub mod tunnel;

#[cfg(not(windows))]
#[path = "unix/about.rs"]
pub mod about;
#[cfg(not(windows))]
#[path = "unix/cage.rs"]
pub mod cage;
#[cfg(not(windows))]
#[path = "unix/console.rs"]
pub mod console;
#[cfg(not(windows))]
#[path = "unix/desktop.rs"]
pub mod desktop;
#[cfg(not(windows))]
#[path = "unix/files.rs"]
pub mod files;
#[cfg(not(windows))]
#[path = "unix/icon.rs"]
pub mod icon;
#[cfg(not(windows))]
#[path = "unix/line.rs"]
pub mod line;
#[cfg(target_os = "macos")]
#[path = "macos/memory.rs"]
pub mod memory;
#[cfg(target_os = "macos")]
#[path = "macos/observe.rs"]
pub mod observe;
#[cfg(not(any(windows, target_os = "macos")))]
#[path = "unix/memory.rs"]
pub mod memory;
#[cfg(not(windows))]
#[path = "unix/notify.rs"]
pub mod notify;
#[cfg(not(windows))]
#[path = "unix/probe.rs"]
pub mod probe;
#[cfg(not(windows))]
#[path = "unix/processes.rs"]
pub mod processes;
#[cfg(not(windows))]
#[path = "unix/registry.rs"]
pub mod registry;
#[cfg(not(windows))]
#[path = "unix/services.rs"]
pub mod services;
#[cfg(not(windows))]
#[path = "unix/signature.rs"]
pub mod signature;
#[cfg(not(windows))]
#[path = "unix/system.rs"]
pub mod system;
#[cfg(not(windows))]
#[path = "unix/tasks.rs"]
pub mod tasks;
#[cfg(not(windows))]
#[path = "unix/trace.rs"]
pub mod trace;
#[cfg(not(windows))]
#[path = "unix/tunnel.rs"]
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
