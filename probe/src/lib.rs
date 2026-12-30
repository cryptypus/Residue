//! Sits in a watched app, writes down which calls it makes, and lets every one of them through unchanged.
//! It understands nothing of what it sees. It reads the memory of the app only through Windows, so a wrong pointer
//! stays a wrong pointer, and it never notes contents: no file data, values, passwords or typed text.
#![no_std]

mod code;
mod hooks;
mod nt;
mod ring;

use core::{ffi::c_void, panic::PanicInfo, sync::atomic::Ordering::{Acquire, Release}};

use residue_wire::{MAGIC, SIGN, Shared, WHOLE, answer, state};

unsafe extern "C" {
    /// Does not exist. Linking fails as soon as any code could panic.
    fn the_probe_could_panic() -> !;
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    // SAFETY: never linked.
    unsafe { the_probe_could_panic() }
}

#[unsafe(no_mangle)]
static _fltused: i32 = 0;

/// Copies memory of this process. False if there is nothing at that address.
///
/// # Safety
/// `to` must have room.
unsafe fn peek(address: usize, to: *mut u8, length: usize) -> bool {
    let mut read = 0;
    // SAFETY: Windows checks the source, the caller vouches for the target.
    let status = unsafe { hooks::read_memory()(nt::SELF, address, to.cast(), length, &raw mut read) };
    status >= 0 && read == length
}

fn peek_words<const N: usize>(address: usize) -> Option<[usize; N]> {
    let mut words = [0; N];
    // SAFETY: the array is as large as what is asked for.
    (address != 0 && unsafe { peek(address, words.as_mut_ptr().cast(), size_of::<[usize; N]>()) }).then_some(words)
}

/// The number of this thread, from where Windows keeps it.
fn thread() -> u32 {
    let id: usize;
    // SAFETY: a fixed place in the block that every thread has.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("mov {}, gs:[0x48]", out(reg) id, options(nostack, readonly, preserves_flags));
        #[cfg(target_arch = "x86")]
        core::arch::asm!("mov {}, fs:[0x24]", out(reg) id, options(nostack, readonly, preserves_flags));
    }
    id as u32
}

/// Maps the shared memory and begins. With `is_running` other threads are held for a moment while code changes.
fn begin(section: isize, is_running: bool) -> u32 {
    const VIEW_UNMAP: u32 = 2;
    const READ_WRITE: u32 = 4;
    let (mut address, mut size) = (0, 0);
    // SAFETY: Windows chooses the address and checks the handle.
    let status = unsafe { nt::NtMapViewOfSection(section, nt::SELF, &raw mut address, 0, 0, core::ptr::null_mut(), &raw mut size, VIEW_UNMAP, 0, READ_WRITE) };
    if status < 0 || size < WHOLE {
        return answer::REFUSED;
    }
    // SAFETY: just mapped, large enough, and never unmapped.
    let shared = unsafe { &*(address as *const Shared) };
    if shared.magic.load(Acquire) != MAGIC {
        // SAFETY: nobody else knows of this view.
        unsafe { nt::NtUnmapViewOfSection(nt::SELF, address) };
        return answer::OTHER;
    }
    put_back(shared);
    let before = ring::shared();
    ring::set(address);
    let is_ready = before.map_or_else(|| hooks::begin(shared, is_running), |before| hooks::resume(shared, before));
    shared.state.store(if is_ready { state::READY } else { state::REFUSED }, Release);
    if is_ready { answer::READY } else { answer::REFUSED }
}

/// The header of the program was changed to load this library first. The app gets to see it as it was.
fn put_back(shared: &Shared) {
    let used = shared.fixes.load(Acquire) as usize;
    for (index, [address, before]) in shared.fix.iter().enumerate() {
        if index < used {
            // SAFETY: Residue wrote these addresses into the header of the program that was just loaded.
            unsafe { hooks::change(address.load(Acquire) as usize, &before.load(Acquire).to_ne_bytes()) };
        }
    }
}

/// Windows calls this first when the library was put into the list of imports of the program.
///
/// # Safety
/// Only for Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn probe_entry(own: usize, reason: u32, _: *mut c_void) -> i32 {
    const LOADED: u32 = 1;
    if reason == LOADED {
        hooks::set_own(own);
        if let Some(section) = left_for_us() {
            begin(section, false);
        }
    }
    // Anything else would end the app.
    1
}

/// The handle that Residue left in front of the new list of imports.
fn left_for_us() -> Option<isize> {
    const IMAGE: usize = 2 * size_of::<usize>();
    // The list of imports is the second entry. It comes later in the header of 64-bit programs.
    const IMPORTS: usize = if size_of::<usize>() == 8 { 24 + 112 + 8 } else { 24 + 96 + 8 };
    // SAFETY: every process has this block.
    let image = unsafe { nt::RtlGetCurrentPeb().add(IMAGE).cast::<usize>().read() };
    let word = |address: usize| {
        let mut word = 0u32;
        // SAFETY: four bytes for four bytes.
        unsafe { peek(address, (&raw mut word).cast(), 4) }.then_some(word as usize)
    };
    let header = image + word(image + 0x3c)?;
    let imports = image + word(header + IMPORTS)?;
    let mut left = [0u64; 2];
    // SAFETY: sixteen bytes for sixteen bytes.
    let is_there = unsafe { peek(imports.wrapping_sub(16), left.as_mut_ptr().cast(), 16) };
    (is_there && left[0] == SIGN).then_some(left[1] as isize)
}

/// Residue calls this in an app that was not started by it, with a handle to the shared memory.
///
/// # Safety
/// Only for Residue.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn residue_begin(section: isize) -> u32 {
    // The memory of an earlier watch is left as it is: a call that began back then may still write to it.
    if ring::watching().is_some() { answer::BUSY } else { begin(section, true) }
}
