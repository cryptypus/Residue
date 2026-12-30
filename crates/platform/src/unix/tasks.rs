//! Scheduled tasks stub on macOS/Unix.

use std::io;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub path: String,
    pub definition: String,
    pub rights: String,
}

impl Task {
    pub fn programs(&self) -> Vec<String> {
        Vec::new()
    }

    pub fn has_password(&self) -> bool {
        false
    }
}

pub fn all() -> io::Result<Vec<Task>> {
    Ok(Vec::new())
}

pub fn get(_path: &str) -> io::Result<Task> {
    Err(io::Error::new(io::ErrorKind::NotFound, "Windows scheduled tasks are not available on macOS"))
}

pub fn remove(_path: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows scheduled tasks are not available on macOS"))
}

pub fn create(_task: &Task) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows scheduled tasks are not available on macOS"))
}
