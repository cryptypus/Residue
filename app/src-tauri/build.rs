use std::{env, fs, path::{Path, PathBuf}};

fn main() {
    tauri_build::build();
    // The installer brings the network card of the sandbox along. A build that was not installed looks for it next to itself.
    let from = Path::new("../../vendor/wintun/wintun.dll");
    println!("cargo::rerun-if-changed={}", from.display());
    let (out, profile) = (PathBuf::from(env::var("OUT_DIR").unwrap()), env::var("PROFILE").unwrap());
    let to = out.ancestors().find(|folder| folder.file_name().is_some_and(|name| *name == *profile)).expect("a folder for the build").join("wintun.dll");
    println!("cargo::rerun-if-changed={}", to.display());
    // It may be in use, and then it is there already.
    if fs::read(&to).ok() != fs::read(from).ok() {
        fs::copy(from, &to).expect("wintun.dll could not be copied");
    }
}
