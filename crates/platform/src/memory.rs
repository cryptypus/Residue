//! Looks at the memory of a watched app from outside. Nothing in it is changed.

use std::ffi::c_void;

use windows::Win32::{
    Foundation::HANDLE,
    System::{
        Diagnostics::Debug::ReadProcessMemory,
        Memory::{MEM_COMMIT, MEM_IMAGE, MEM_PRIVATE, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQueryEx},
        ProcessStatus::{GetMappedFileNameW, PSAPI_WORKING_SET_EX_INFORMATION, QueryWorkingSetEx},
        Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
    },
};

use crate::{handle::{Owned, from_wide}, probe::{is_32, is_protected}};

pub const PAGE: u64 = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The app's own, such as what it works with.
    Private,
    /// Shared with others, or a file that is only read.
    Mapped,
    /// A program or library.
    Image,
}

/// Pages next to each other with the same rights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub address: u64,
    pub size: u64,
    /// Where the piece begins that was asked for at once.
    pub area: u64,
    pub kind: Kind,
    pub can_write: bool,
    pub can_run: bool,
}

pub struct Memory {
    process: Owned,
    pub is_32: bool,
}

impl Memory {
    /// None for a process that Windows protects, that has ended, or that this account may not look into.
    pub fn open(id: u32) -> Option<Self> {
        // SAFETY: only asks for the right to read, and the handle becomes ours.
        let process = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, id) }.map(Owned).ok()?;
        if is_protected(process.0) {
            return None;
        }
        Some(Self { is_32: is_32(process.0), process })
    }

    fn process(&self) -> HANDLE {
        self.process.0
    }

    /// Everything that can be read, in order.
    pub fn regions(&self) -> Vec<Region> {
        const MOST: usize = 200_000;
        let (mut found, mut at) = (Vec::new(), 0usize);
        while found.len() < MOST {
            let mut about = MEMORY_BASIC_INFORMATION::default();
            // SAFETY: the size is the one of our variable.
            if unsafe { VirtualQueryEx(self.process(), Some(at as *const c_void), &raw mut about, size_of_val(&about)) } == 0 {
                break;
            }
            let rights = about.Protect.0;
            if about.State == MEM_COMMIT && rights & (PAGE_GUARD.0 | PAGE_NOACCESS.0) == 0 {
                found.push(Region {
                    address: about.BaseAddress as u64,
                    size: about.RegionSize as u64,
                    area: about.AllocationBase as u64,
                    kind: if about.Type == MEM_IMAGE { Kind::Image } else if about.Type == MEM_PRIVATE { Kind::Private } else { Kind::Mapped },
                    // Writable, copied when written, and both of them for code.
                    can_write: rights & 0xcc != 0,
                    can_run: rights & 0xf0 != 0,
                });
            }
            match (about.BaseAddress as usize).checked_add(about.RegionSize) {
                Some(next) if next > at => at = next,
                _ => break,
            }
        }
        found
    }

    /// Fills the buffer. Pages that went away in between stay zero, and false is returned.
    pub fn read(&self, address: u64, buffer: &mut [u8]) -> bool {
        const PART: usize = 1 << 20;
        let read = |at: u64, part: &mut [u8]| {
            // SAFETY: the buffer is as large as claimed.
            unsafe { ReadProcessMemory(self.process(), at as *const c_void, part.as_mut_ptr().cast(), part.len(), None) }.is_ok()
        };
        let mut is_whole = true;
        for (index, part) in buffer.chunks_mut(PART).enumerate() {
            let at = address + (index * PART) as u64;
            if read(at, part) {
                continue;
            }
            is_whole = false;
            for (index, page) in part.chunks_mut(PAGE as usize).enumerate() {
                if !read(at + index as u64 * PAGE, page) {
                    page.fill(0);
                }
            }
        }
        is_whole
    }

    /// How many pages of a loaded program are no longer the ones of its file.
    pub fn changed_pages(&self, address: u64, size: u64) -> usize {
        const IS_VALID: usize = 1;
        const IS_SHAREABLE: usize = 1 << 15;
        let mut pages: Vec<PSAPI_WORKING_SET_EX_INFORMATION> = (0..size.div_ceil(PAGE)).map(|page| PSAPI_WORKING_SET_EX_INFORMATION { VirtualAddress: (address + page * PAGE) as *mut c_void, ..Default::default() }).collect();
        // SAFETY: the list is as large as claimed.
        if unsafe { QueryWorkingSetEx(self.process(), pages.as_mut_ptr().cast(), size_of_val(pages.as_slice()) as u32) }.is_err() {
            return 0;
        }
        // SAFETY: both ways to look at it are plain numbers.
        pages.iter().map(|page| unsafe { page.VirtualAttributes.Flags }).filter(|flags| flags & IS_VALID != 0 && flags & IS_SHAREABLE == 0).count()
    }

    /// The file behind a loaded program, as Windows names it inside: `\Device\HarddiskVolume3\…`.
    pub fn file_of(&self, address: u64) -> Option<String> {
        let mut path = [0u16; 1024];
        // SAFETY: the buffer says its own length.
        let length = unsafe { GetMappedFileNameW(self.process(), address as *const c_void, &mut path) };
        (length > 0).then(|| from_wide(&path))
    }
}
