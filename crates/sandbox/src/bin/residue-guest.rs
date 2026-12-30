#![windows_subsystem = "windows"]

//! The part of Residue that runs inside the machine. Anywhere else it ends at once.

use std::{env, fs, path::PathBuf};

fn main() {
    let words: Vec<String> = env::args().skip(1).collect();
    let folder = match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["line"] => None,
        ["folder", folder] => Some(PathBuf::from(folder)),
        _ => return,
    };
    if let Err(error) = residue_sandbox::inside::run(folder.as_deref()) {
        if residue_sandbox::inside::is_machine() {
            let _ = fs::write(env::temp_dir().join("residue-guest.txt"), error.to_string());
        }
        std::process::exit(1);
    }
}
