//! Process probe stubs on macOS/Unix (DLL injection probing is Windows-only).

use std::{io, path::Path, time::Instant};

use residue_core::record::Call;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    IsProtected,
    IsClosed,
    IsContained,
    NeedsRights,
    HasEnded,
    NoProbe,
    IsWatched,
    IsOld,
    Failed,
}

#[derive(Debug, Clone)]
pub struct Probes {
    pub for_64: Option<String>,
    pub for_32: Option<String>,
}

impl Probes {
    pub fn in_folder(_folder: &Path) -> Self {
        Self { for_64: None, for_32: None }
    }
}

pub struct Sleeping {
    pub id: u32,
}

impl Sleeping {
    pub fn new(_program: &str, _words: &str) -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Suspended process probing is only available on Windows"))
    }

    pub fn new_in(_program: &str, _words: &str, _folder: &Path) -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Suspended process probing is only available on Windows"))
    }

    pub fn end(self) {}
    pub fn wake(self) {}
}

pub struct Probe {
    pub id: u32,
}

impl Probe {
    pub fn before_start(_id: u32, _probes: &Probes) -> Result<Self, Refusal> {
        Err(Refusal::NoProbe)
    }

    pub fn join(_id: u32, _probes: &Probes) -> Result<Self, Refusal> {
        Err(Refusal::NoProbe)
    }

    pub fn beat(&self) {}
    pub fn end(&self) {}
    pub fn asks(&self) -> Vec<(usize, u32)> { Vec::new() }
    pub fn rooms(&self) -> Vec<u64> { Vec::new() }
    pub fn answer(&self, _ask: usize, _process: u32) {}
    pub fn lost(&self) -> u64 { 0 }
    pub fn is_32(&self) -> bool { false }
    pub fn is_ready(&self) -> bool { false }
    pub fn is_refused(&self) -> bool { true }
    pub fn unwatched(&self) -> Vec<&'static str> { Vec::new() }
    pub fn watched(&self) -> usize { 0 }
    pub fn exit(&self) -> Option<u32> { Some(0) }
    pub fn read(&mut self, _most: usize, mut _each: impl FnMut(&Call)) -> usize { 0 }
}

pub fn ticks() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as u64
}

pub fn ticks_per_second() -> u64 {
    1_000_000_000
}
