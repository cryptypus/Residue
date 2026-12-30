//! The few functions of ntdll that are needed. Nothing else is linked.

use core::ffi::c_void;

pub type Status = i32;
pub const SELF: isize = -1;

#[cfg_attr(target_arch = "x86", link(name = "ntdll.dll", kind = "raw-dylib", modifiers = "+verbatim", import_name_type = "undecorated"))]
#[cfg_attr(not(target_arch = "x86"), link(name = "ntdll.dll", kind = "raw-dylib", modifiers = "+verbatim"))]
unsafe extern "system" {
    pub fn NtReadVirtualMemory(process: isize, address: usize, buffer: *mut c_void, size: usize, read: *mut usize) -> Status;
    pub fn NtProtectVirtualMemory(process: isize, address: *mut usize, size: *mut usize, protection: u32, before: *mut u32) -> Status;
    pub fn NtAllocateVirtualMemory(process: isize, address: *mut usize, zero_bits: usize, size: *mut usize, kind: u32, protection: u32) -> Status;
    pub fn NtQueryVirtualMemory(process: isize, address: usize, class: u32, buffer: *mut c_void, size: usize, written: *mut usize) -> Status;
    pub fn NtMapViewOfSection(section: isize, process: isize, address: *mut usize, zero_bits: usize, commit: usize, offset: *mut i64, size: *mut usize, inherit: u32, kind: u32, protection: u32) -> Status;
    pub fn NtUnmapViewOfSection(process: isize, address: usize) -> Status;
    pub fn NtQueryInformationProcess(process: isize, class: u32, buffer: *mut c_void, size: u32, written: *mut u32) -> Status;
    pub fn NtResumeThread(thread: isize, before: *mut u32) -> Status;
    pub fn NtSuspendThread(thread: isize, before: *mut u32) -> Status;
    pub fn NtGetContextThread(thread: isize, context: *mut c_void) -> Status;
    pub fn NtGetNextThread(process: isize, thread: isize, access: u32, attributes: u32, flags: u32, next: *mut isize) -> Status;
    pub fn NtQueryInformationThread(thread: isize, class: u32, buffer: *mut c_void, size: u32, written: *mut u32) -> Status;
    pub fn NtDelayExecution(alertable: u8, time: *const i64) -> Status;
    pub fn NtClose(handle: isize) -> Status;
    pub fn NtFlushInstructionCache(process: isize, address: usize, size: usize) -> Status;
    pub fn RtlQueryPerformanceCounter(time: *mut i64) -> i32;
    pub fn RtlCaptureStackBackTrace(skip: u32, count: u32, frames: *mut usize, hash: *mut u32) -> u16;
    pub fn RtlGetCurrentPeb() -> *const u8;
    pub fn LdrRegisterDllNotification(flags: u32, callback: unsafe extern "system" fn(u32, *const Notice, *mut c_void), context: *mut c_void, cookie: *mut usize) -> Status;
    pub fn LdrEnumerateLoadedModules(reserved: u32, callback: unsafe extern "system" fn(*const u8, *mut c_void, *mut u8), context: *mut c_void) -> Status;
}

#[repr(C)]
pub struct Unicode {
    pub length: u16,
    pub room: u16,
    pub text: *const u16,
}

#[repr(C)]
pub struct Notice {
    pub flags: u32,
    pub path: *const Unicode,
    pub name: *const Unicode,
    pub base: usize,
    pub size: u32,
}

/// Interrupt time, which Windows shows every program at the same place.
pub fn interrupt_time() -> u64 {
    const LOW: *const u32 = 0x7ffe_0008 as *const u32;
    loop {
        // SAFETY: this page is mapped in every process.
        let (high, low, again) = unsafe { (LOW.add(1).read_volatile(), LOW.read_volatile(), LOW.add(2).read_volatile()) };
        if high == again {
            return u64::from(high) << 32 | u64::from(low);
        }
    }
}

pub fn now() -> u64 {
    let mut time = 0;
    // SAFETY: only writes to our variable.
    unsafe { RtlQueryPerformanceCounter(&raw mut time) };
    time as u64
}

// The compiler expects these. Without a C library somebody has to provide them.

/// # Safety
/// As in C.
#[unsafe(no_mangle)]
unsafe extern "C" fn memcpy(to: *mut c_void, from: *const c_void, count: usize) -> *mut c_void {
    // SAFETY: the registers are put back, and only `count` bytes are touched.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("xchg rsi, {from}", "rep movsb", "mov rsi, {from}", from = inout(reg) from => _, inout("rcx") count => _, inout("rdi") to => _, options(nostack, preserves_flags));
        #[cfg(target_arch = "x86")]
        core::arch::asm!("xchg esi, {from}", "rep movsb", "mov esi, {from}", from = inout(reg) from => _, inout("ecx") count => _, inout("edi") to => _, options(nostack, preserves_flags));
    }
    to
}

/// # Safety
/// As in C.
#[unsafe(no_mangle)]
unsafe extern "C" fn memset(to: *mut c_void, value: i32, count: usize) -> *mut c_void {
    // SAFETY: only `count` bytes are touched.
    unsafe {
        #[cfg(target_arch = "x86_64")]
        core::arch::asm!("rep stosb", inout("rcx") count => _, inout("rdi") to => _, in("al") value as u8, options(nostack, preserves_flags));
        #[cfg(target_arch = "x86")]
        core::arch::asm!("rep stosb", inout("ecx") count => _, inout("edi") to => _, in("al") value as u8, options(nostack, preserves_flags));
    }
    to
}
