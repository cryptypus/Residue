//! Windows services stub on macOS/Unix.

use std::io;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub title: String,
    pub kind: u32,
    pub start: u32,
    pub on_error: u32,
    pub command: String,
    pub group: String,
    pub needs: Vec<String>,
    pub account: String,
    pub rights: Vec<u8>,
}

impl Settings {
    pub fn is_driver(&self) -> bool {
        false
    }
}

pub fn settings(_name: &str) -> io::Result<Option<Settings>> {
    Ok(None)
}

pub fn remove(_name: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows services are not available on macOS"))
}

pub fn create(_name: &str, _settings: &Settings) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows services are not available on macOS"))
}
