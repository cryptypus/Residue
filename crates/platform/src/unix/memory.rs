//! Process memory inspection stubs on macOS/Unix.

pub const PAGE: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Private,
    Mapped,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub address: u64,
    pub size: u64,
    pub area: u64,
    pub kind: Kind,
    pub can_write: bool,
    pub can_run: bool,
}

pub struct Memory {
    pub is_32: bool,
}

impl Memory {
    pub fn open(_id: u32) -> Option<Self> {
        None
    }

    pub fn regions(&self) -> Vec<Region> {
        Vec::new()
    }

    pub fn read(&self, _address: u64, buffer: &mut [u8]) -> bool {
        buffer.fill(0);
        false
    }

    pub fn changed_pages(&self, _address: u64, _size: u64) -> usize {
        0
    }

    pub fn file_of(&self, _address: u64) -> Option<String> {
        None
    }
}
