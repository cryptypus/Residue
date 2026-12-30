//! ETW tracing stub on macOS/Unix (Event Tracing for Windows is Windows-only).

use std::io;

use residue_core::events::Source;

#[derive(Debug, Clone, Copy)]
pub struct Heard<'a> {
    pub source: Source,
    pub id: u16,
    pub version: u8,
    pub process: u32,
    pub thread: u32,
    pub time: u64,
    pub data: &'a [u8],
}

pub struct Session;

impl Session {
    pub fn start(_name: &str, _listener: impl Fn(&Heard) + Send + Sync + 'static) -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Live kernel tracing (ETW) is only available on Windows"))
    }

    pub fn dropped(&self) -> u64 {
        0
    }
}
