//! Notifications on macOS/Unix.

pub fn warn(title: &str, body: &str) {
    eprintln!("[Residue] {title}: {body}");
}
