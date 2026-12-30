//! Leads watched functions through `dispatch`, which makes the real call and writes it down.

use core::{
    arch::global_asm,
    ffi::c_void,
    mem::{MaybeUninit, transmute},
    ptr,
    sync::atomic::{AtomicIsize, AtomicU8, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release}},
};

use residue_wire::{How, Kind, LOADED, MOST_ARGS, MOST_FRAMES, ROOM, SPECS, Shared, When, hooked};

use crate::{code, nt, peek, peek_words, ring::{self, Call, Text}};

/// One watched function. The real one can be called through `original`.
struct Hook {
    /// The library it is in, so that the same one is not changed twice.
    module: AtomicUsize,
    target: AtomicUsize,
    original: AtomicUsize,
    relay: AtomicUsize,
    /// Whether the jump still has to be written.
    is_planned: AtomicU8,
}

#[expect(clippy::declare_interior_mutable_const, reason = "only used to fill the array")]
const EMPTY: Hook = Hook { module: AtomicUsize::new(0), target: AtomicUsize::new(0), original: AtomicUsize::new(0), relay: AtomicUsize::new(0), is_planned: AtomicU8::new(0) };
static HOOKS: [Hook; ROOM] = [EMPTY; ROOM];

/// Our own place in memory. Its frames are left out of every stack.
static OWN: AtomicUsize = AtomicUsize::new(0);
const OWN_SIZE: usize = 0x10000;

static READ_MEMORY: AtomicUsize = AtomicUsize::new(0);
/// Of user32 and gdi32, once they are there.
static WINDOW_OF: AtomicUsize = AtomicUsize::new(0);
static DESKTOP: AtomicUsize = AtomicUsize::new(0);
static KIND_OF: AtomicUsize = AtomicUsize::new(0);

pub fn set_own(address: usize) {
    OWN.store(address, Release);
}

type ReadMemory = unsafe extern "system" fn(isize, usize, *mut c_void, usize, *mut usize) -> nt::Status;

/// The real one, also after it is watched itself.
pub fn read_memory() -> ReadMemory {
    match READ_MEMORY.load(Relaxed) {
        0 => nt::NtReadVirtualMemory,
        // SAFETY: only ever set to a copy of that function.
        address => unsafe { transmute::<usize, ReadMemory>(address) },
    }
}

// Keeps the arguments together in memory and hands their address on. A stack can be walked through it.
#[cfg(target_arch = "x86_64")]
global_asm!(
    ".globl residue_enter",
    ".seh_proc residue_enter",
    "residue_enter:",
    "mov [rsp + 8], rcx",
    "mov [rsp + 16], rdx",
    "mov [rsp + 24], r8",
    "mov [rsp + 32], r9",
    "sub rsp, 40",
    ".seh_stackalloc 40",
    ".seh_endprologue",
    "lea rcx, [rsp + 48]",
    "mov edx, r11d",
    "call {dispatch}",
    "add rsp, 40",
    "ret",
    ".seh_endproc",
    dispatch = sym dispatch,
);
#[cfg(target_arch = "x86")]
global_asm!(
    ".globl _residue_enter",
    "_residue_enter:",
    "lea ecx, [esp + 12]",
    "push dword ptr [esp + 4]",
    "push ecx",
    "call {dispatch}",
    "ret 4",
    dispatch = sym dispatch,
);

unsafe extern "C" {
    fn residue_enter();
}

const RELAY: usize = 32;
const SLOT: usize = 96;
/// The most code that is moved, and a jump back.
const MOST_MOVED: usize = 24;

#[cfg(target_arch = "x86_64")]
unsafe fn write_jump(at: *mut u8, to: usize) {
    // SAFETY: the caller has room for 14 bytes: `jmp [rip]`, and the address right behind it.
    unsafe {
        at.cast::<[u8; 6]>().write([0xff, 0x25, 0, 0, 0, 0]);
        at.add(6).cast::<usize>().write_unaligned(to);
    }
}

#[cfg(target_arch = "x86")]
unsafe fn write_jump(at: *mut u8, to: usize) {
    // SAFETY: the caller has room for 5 bytes.
    unsafe {
        at.write(0xe9);
        at.add(1).cast::<usize>().write_unaligned(to.wrapping_sub(at as usize + 5));
    }
}

#[cfg(target_arch = "x86_64")]
unsafe fn write_relay(at: *mut u8, index: usize, _args: usize) {
    // SAFETY: the relay has 32 bytes. `mov r11d, index`, and a jump.
    unsafe {
        at.cast::<[u8; 2]>().write([0x41, 0xbb]);
        at.add(2).cast::<u32>().write_unaligned(index as u32);
        write_jump(at.add(6), residue_enter as *const () as usize);
    }
}

#[cfg(target_arch = "x86")]
unsafe fn write_relay(at: *mut u8, index: usize, args: usize) {
    // SAFETY: the relay has 32 bytes. `push index; call; ret bytes`.
    unsafe {
        at.write(0x68);
        at.add(1).cast::<u32>().write_unaligned(index as u32);
        at.add(5).write(0xe8);
        at.add(6).cast::<usize>().write_unaligned((residue_enter as *const () as usize).wrapping_sub(at as usize + 10));
        at.add(10).write(0xc2);
        at.add(11).cast::<u16>().write_unaligned((args * 4) as u16);
    }
}

/// Memory that a jump of 5 bytes reaches from `near`.
fn room_near(near: usize, size: usize) -> Option<usize> {
    const RESERVE_AND_COMMIT: u32 = 0x3000;
    const READ_WRITE: u32 = 4;
    const STEP: usize = 0x10000;
    const FREE: u32 = 0x10000;
    let take = |mut at: usize| {
        let mut size = size;
        // SAFETY: Windows only gives out memory that is free.
        (unsafe { nt::NtAllocateVirtualMemory(nt::SELF, &raw mut at, 0, &raw mut size, RESERVE_AND_COMMIT, READ_WRITE) } >= 0).then_some(at)
    };
    if cfg!(target_arch = "x86") {
        return take(0);
    }
    // Downwards from the library, skipping what is taken.
    let mut at = near & !(STEP - 1);
    let lowest = near.saturating_sub(0x7000_0000);
    while at > lowest + STEP {
        at -= STEP;
        // MEMORY_BASIC_INFORMATION: base, begin of the whole area, …, state.
        let mut about = [0usize; 6];
        // SAFETY: 48 bytes, as many as it is on 64 bits.
        if unsafe { nt::NtQueryVirtualMemory(nt::SELF, at, 0, about.as_mut_ptr().cast(), 48, ptr::null_mut()) } < 0 {
            return None;
        }
        if about[4] as u32 == FREE {
            if let Some(found) = take(at) {
                return Some(found);
            }
        } else if about[1] != 0 && about[1] < at {
            at = about[1] & !(STEP - 1);
        }
    }
    None
}

/// Writes over code or a header, and leaves the protection as it was.
///
/// # Safety
/// The bytes must make sense there.
pub unsafe fn change(address: usize, bytes: &[u8]) -> bool {
    const ALL: u32 = 0x40;
    const COPY: u32 = 4;
    let protect = |protection: u32| {
        let (mut at, mut size, mut before) = (address, bytes.len(), 0);
        // SAFETY: Windows checks the address.
        (unsafe { protect_memory()(nt::SELF, &raw mut at, &raw mut size, protection, &raw mut before) } >= 0).then_some(before)
    };
    let Some(before) = protect(ALL).or_else(|| protect(COPY)) else { return false };
    // SAFETY: writable as of now.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), address as *mut u8, bytes.len());
        nt::NtFlushInstructionCache(nt::SELF, address, bytes.len());
    }
    protect(before);
    true
}

type Protect = unsafe extern "system" fn(isize, *mut usize, *mut usize, u32, *mut u32) -> nt::Status;
static PROTECT: AtomicUsize = AtomicUsize::new(0);

fn protect_memory() -> Protect {
    match PROTECT.load(Relaxed) {
        0 => nt::NtProtectVirtualMemory,
        // SAFETY: only ever set to a copy of that function.
        address => unsafe { transmute::<usize, Protect>(address) },
    }
}

/// Lets a library name its functions one after the other. Windows has loaded it, so its lists are in order.
///
/// # Safety
/// `base` must be a loaded library of `size` bytes.
unsafe fn exports(base: usize, size: usize, mut each: impl FnMut(*const u8, usize)) {
    // SAFETY: every place is checked against the size of the library.
    unsafe {
        let word = |at: usize| if at + 4 <= size { ((base + at) as *const u32).read_unaligned() as usize } else { 0 };
        let header = word(0x3c);
        let list = word(header + if size_of::<usize>() == 8 { 24 + 112 } else { 24 + 96 });
        let list_size = word(header + 4 + if size_of::<usize>() == 8 { 24 + 112 } else { 24 + 96 });
        if list == 0 {
            return;
        }
        let (functions, names, places) = (word(list + 28), word(list + 32), word(list + 36));
        for index in 0..word(list + 24) {
            let name = word(names + index * 4);
            let place = places + index * 2;
            if name == 0 || name >= size || place + 2 > size {
                return;
            }
            let function = word(functions + usize::from(((base + place) as *const u16).read_unaligned()) * 4);
            // One that lies in the list itself only names a function of another library.
            if function != 0 && function + 32 <= size && !(list..list + list_size).contains(&function) {
                each((base + name) as *const u8, base + function);
            }
        }
    }
}

/// # Safety
/// `text` must end with a zero.
unsafe fn is_named(mut text: *const u8, name: &str) -> bool {
    for byte in name.bytes() {
        // SAFETY: stops at the first difference, so also at the zero.
        unsafe {
            if text.read() != byte {
                return false;
            }
            text = text.add(1);
        }
    }
    // SAFETY: everything before was equal and had no zero.
    unsafe { text.read() == 0 }
}

/// # Safety
/// `name` must be a valid UNICODE_STRING.
unsafe fn is_module(name: &nt::Unicode, module: &str) -> bool {
    usize::from(name.length) == module.len() * 2 && module.bytes().enumerate().all(|(index, byte)| {
        // SAFETY: within the length.
        let letter = unsafe { name.text.add(index).read() };
        letter < 128 && (letter as u8).to_ascii_lowercase() == byte
    })
}

/// Prepares everything for the functions of one library, but does not change it yet.
///
/// # Safety
/// `base` must be a loaded library of `size` bytes.
unsafe fn plan(shared: &Shared, name: &nt::Unicode, base: usize, size: usize) {
    // SAFETY: as promised by the caller.
    unsafe {
        let is_user = is_module(name, "user32.dll");
        if is_user || is_module(name, "gdi32.dll") {
            exports(base, size, |text, address| {
                for (wanted, place) in [("WindowFromDC", &WINDOW_OF), ("GetDesktopWindow", &DESKTOP), ("GetObjectType", &KIND_OF)] {
                    if is_named(text, wanted) {
                        place.store(address, Release);
                    }
                }
            });
            return;
        }
        let of_this = |index: usize| SPECS.get(index).is_some_and(|spec| is_module(name, spec.module));
        let count = (0..SPECS.len()).filter(|index| of_this(*index)).count();
        // Everything of this library was done when somebody listened before.
        let is_done = HOOKS.iter().enumerate().any(|(index, hook)| of_this(index) && hook.module.load(Acquire) == base);
        if count == 0 || is_done {
            return;
        }
        for (index, (hook, state)) in HOOKS.iter().zip(&shared.hooked).enumerate() {
            if of_this(index) && hook.module.load(Acquire) != base {
                state.store(hooked::MISSING, Relaxed);
            }
        }
        let Some(room) = room_near(base, count * SLOT) else { return };
        for place in &shared.rooms {
            if place.compare_exchange(0, room as u64, AcqRel, Relaxed).is_ok() {
                break;
            }
        }
        let mut next = room;
        exports(base, size, |text, address| {
            for (index, ((spec, hook), state)) in SPECS.iter().zip(&HOOKS).zip(&shared.hooked).enumerate() {
                if !of_this(index) || !is_named(text, spec.name) || hook.module.swap(base, Release) == base || next + SLOT > room + count * SLOT {
                    continue;
                }
                let begin = &*(address as *const [u8; 32]);
                let moved = match spec.how {
                    How::Kernel => code::kernel_call(begin, spec.args.len()),
                    How::Library => code::begin(begin),
                };
                let Some(moved) = moved.filter(|moved| *moved <= MOST_MOVED) else {
                    state.store(hooked::UNKNOWN_CODE, Relaxed);
                    continue;
                };
                let (relay, original) = (next, next + RELAY);
                next += SLOT;
                write_relay(relay as *mut u8, index, spec.args.len());
                ptr::copy_nonoverlapping(address as *const u8, original as *mut u8, moved);
                if spec.how == How::Library {
                    write_jump((original + moved) as *mut u8, address + moved);
                }
                hook.target.store(address, Release);
                hook.original.store(original, Release);
                hook.relay.store(relay, Release);
                hook.is_planned.store(1, Release);
            }
        });
        // From now on it is code, and can no longer be written.
        const READ_AND_RUN: u32 = 0x20;
        let (mut at, mut length, mut before) = (room, count * SLOT, 0);
        if protect_memory()(nt::SELF, &raw mut at, &raw mut length, READ_AND_RUN, &raw mut before) < 0 {
            for hook in &HOOKS {
                if hook.module.load(Acquire) == base {
                    hook.is_planned.store(0, Release);
                }
            }
        }
    }
}

/// Writes the jumps that were planned, of one library or of all.
fn carry_out(shared: &Shared, module: Option<usize>) {
    for ((spec, hook), state) in SPECS.iter().zip(&HOOKS).zip(&shared.hooked) {
        if module.is_some_and(|module| hook.module.load(Acquire) != module) || hook.is_planned.swap(0, Acquire) == 0 {
            continue;
        }
        let (target, original) = (hook.target.load(Acquire), hook.original.load(Acquire));
        let distance = (hook.relay.load(Acquire) as i64 - target as i64 - code::JUMP as i64) as i32;
        let [a, b, c, d] = distance.to_le_bytes();
        // SAFETY: the bytes that are written over were moved to `original` before.
        let is_changed = unsafe { change(target, &[0xe9, a, b, c, d]) };
        state.store(if is_changed { hooked::YES } else { hooked::UNKNOWN_CODE }, Release);
        // From here on our own calls go to the real functions.
        match spec.name {
            "NtReadVirtualMemory" if is_changed => READ_MEMORY.store(original, Release),
            "NtProtectVirtualMemory" if is_changed => PROTECT.store(original, Release),
            _ => {}
        }
    }
}

/// Holds all other threads while code changes. None of them may stand in the middle of what is changed.
/// Their handles lie in one fixed place, because the stack is small. This happens once in the life of an app.
struct Held(usize);

static THREADS: [AtomicIsize; 1024] = [const { AtomicIsize::new(0) }; 1024];

impl Held {
    fn stop_all() -> Option<Self> {
        for _ in 0..20 {
            let held = Self::try_all()?;
            if held.is_safe() {
                return Some(held);
            }
            drop(held);
            ring::pause(10_000);
        }
        None
    }

    fn try_all() -> Option<Self> {
        // Suspend, read registers, and ask for the number.
        const ACCESS: u32 = 0x2 | 0x8 | 0x40;
        let mut held = Self(0);
        let mut last = 0;
        loop {
            let mut next = 0;
            // SAFETY: goes through the threads of this process. Every handle is closed.
            unsafe {
                if nt::NtGetNextThread(nt::SELF, last, ACCESS, 0, 0, &raw mut next) < 0 {
                    return Some(held);
                }
                last = next;
                // THREAD_BASIC_INFORMATION: status, block, process, thread, two more, and on 32 bits another one.
                let mut about = [0usize; if WORD == 8 { 6 } else { 7 }];
                let is_known = nt::NtQueryInformationThread(next, 0, about.as_mut_ptr().cast(), size_of_val(&about) as u32, ptr::null_mut()) >= 0;
                // Without its number it could be this thread. Nobody would wake it again.
                let Some(place) = THREADS.get(held.0).filter(|_| is_known) else {
                    nt::NtClose(next);
                    return None;
                };
                place.store(next, Relaxed);
                if about[3] as u32 == crate::thread() || nt::NtSuspendThread(next, ptr::null_mut()) < 0 {
                    // Kept for the walk, but it is not held.
                    place.store(-next, Relaxed);
                }
                held.0 += 1;
            }
        }
    }

    fn threads(&self) -> impl Iterator<Item = isize> {
        THREADS.iter().take(self.0).map(|thread| thread.load(Relaxed))
    }

    fn is_safe(&self) -> bool {
        #[repr(C, align(16))]
        struct Context(MaybeUninit<[u8; 1232]>);
        const FLAGS: (usize, u32) = if cfg!(target_arch = "x86_64") { (0x30, 0x10_0001) } else { (0, 0x1_0001) };
        const PLACE: usize = if cfg!(target_arch = "x86_64") { 0xf8 } else { 0xb8 };
        for thread in self.threads().filter(|thread| *thread > 0) {
            let mut context = Context(MaybeUninit::uninit());
            let bytes = context.0.as_mut_ptr().cast::<u8>();
            // SAFETY: both places lie within the context, which is as large as Windows needs.
            let at = unsafe {
                bytes.add(FLAGS.0).cast::<u32>().write(FLAGS.1);
                if nt::NtGetContextThread(thread, bytes.cast()) < 0 {
                    continue;
                }
                bytes.add(PLACE).cast::<usize>().read()
            };
            if HOOKS.iter().any(|hook| hook.is_planned.load(Acquire) == 1 && (1..MOST_MOVED).contains(&at.wrapping_sub(hook.target.load(Acquire)))) {
                return false;
            }
        }
        true
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        for thread in self.threads() {
            // SAFETY: our own handles. Only threads that we stopped go on.
            unsafe {
                if thread > 0 {
                    nt::NtResumeThread(thread, ptr::null_mut());
                }
                nt::NtClose(if thread < 0 { -thread } else { thread });
            }
        }
    }
}

pub fn begin(shared: &'static Shared, is_running: bool) -> bool {
    let mut cookie = 0;
    // SAFETY: both functions stay for as long as the app runs, and so does the shared memory.
    unsafe {
        if nt::LdrRegisterDllNotification(0, on_library, ptr::null_mut(), &raw mut cookie) < 0 {
            return false;
        }
        nt::LdrEnumerateLoadedModules(0, on_loaded_before, ptr::null_mut());
    }
    if is_running {
        let Some(held) = Held::stop_all() else { return false };
        carry_out(shared, None);
        drop(held);
    } else {
        carry_out(shared, None);
    }
    shared.hooked.iter().any(|state| state.load(Acquire) == hooked::YES)
}

/// Somebody listens again. The functions are still watched from the first time, so only the memory is new.
pub fn resume(shared: &'static Shared, before: &Shared) -> bool {
    for (new, old) in shared.hooked.iter().zip(&before.hooked) {
        // A library that is loaded right now has already written into the new one.
        let _ = new.compare_exchange(hooked::NOT_YET, old.load(Acquire), Release, Relaxed);
    }
    // SAFETY: only tells which libraries there are.
    unsafe { nt::LdrEnumerateLoadedModules(0, on_loaded_before, ptr::null_mut()) };
    shared.hooked.iter().any(|state| state.load(Acquire) == hooked::YES)
}

/// # Safety
/// Called by Windows with an entry of its list of libraries.
unsafe extern "system" fn on_loaded_before(entry: *const u8, _: *mut c_void, stop: *mut u8) {
    const WORD: usize = size_of::<usize>();
    // SAFETY: LDR_DATA_TABLE_ENTRY: three lists of two pointers each, address, entry point, size, path, name.
    unsafe {
        stop.write(0);
        let base = entry.add(6 * WORD).cast::<usize>().read();
        let size = entry.add(8 * WORD).cast::<u32>().read();
        let path = entry.add(9 * WORD).cast::<nt::Unicode>();
        note_library(&*path, &*path.add(1), base, size as usize);
    }
}

/// # Safety
/// Called by Windows while no other library can be loaded.
unsafe extern "system" fn on_library(reason: u32, notice: *const nt::Notice, _: *mut c_void) {
    const IS_LOADED: u32 = 1;
    if reason != IS_LOADED {
        return;
    }
    // SAFETY: the notice is valid during the call.
    unsafe {
        let notice = &*notice;
        note_library(&*notice.path, &*notice.name, notice.base, notice.size as usize);
    }
    if let (Some(shared), Some(notice)) = (ring::shared(), unsafe { notice.as_ref() }) {
        // Nobody runs code of a library that is only being loaded.
        carry_out(shared, Some(notice.base));
    }
}

/// # Safety
/// Everything must be as Windows describes it.
unsafe fn note_library(path: &nt::Unicode, name: &nt::Unicode, base: usize, size: usize) {
    let Some(shared) = ring::shared() else { return };
    if base == OWN.load(Acquire) {
        return;
    }
    let mut text = Text::new();
    text.add(2, path.text as usize, usize::from(path.length));
    let mut args = [0; MOST_ARGS];
    args[0] = base as u64;
    args[1] = size as u64;
    let time = nt::now();
    ring::write(shared, &Call { spec: LOADED, start: time, end: time, result: 0, args: &args, count: 2, frames: ptr::null(), frame_count: 0, text: &text });
    // SAFETY: as promised by the caller.
    unsafe { plan(shared, name, base, size) };
}

// ---- a call

macro_rules! call {
    ($original:ident $args:ident $count:ident: $($number:literal ($($index:literal)*))*) => {
        // SAFETY: the caller made this call with exactly these arguments.
        unsafe {
            match $count {
                $($number => transmute::<usize, unsafe extern "system" fn($(call!(@ $index)),*) -> usize>($original)($(*$args.add($index)),*),)*
                _ => 0,
            }
        }
    };
    (@ $index:literal) => { usize };
}

#[rustfmt::skip]
unsafe fn pass_on(original: usize, args: *const usize, count: usize) -> usize {
    call!(original args count: 0 () 1 (0) 2 (0 1) 3 (0 1 2) 4 (0 1 2 3) 5 (0 1 2 3 4) 6 (0 1 2 3 4 5) 7 (0 1 2 3 4 5 6) 8 (0 1 2 3 4 5 6 7)
        9 (0 1 2 3 4 5 6 7 8) 10 (0 1 2 3 4 5 6 7 8 9) 11 (0 1 2 3 4 5 6 7 8 9 10) 12 (0 1 2 3 4 5 6 7 8 9 10 11)
        13 (0 1 2 3 4 5 6 7 8 9 10 11 12) 14 (0 1 2 3 4 5 6 7 8 9 10 11 12 13))
}

fn is_screen(canvas: usize) -> bool {
    const A_WINDOW: u32 = 3;
    let (window_of, desktop, kind_of) = (WINDOW_OF.load(Acquire), DESKTOP.load(Acquire), KIND_OF.load(Acquire));
    if window_of == 0 || desktop == 0 || kind_of == 0 || canvas == 0 {
        return false;
    }
    // SAFETY: these are WindowFromDC, GetDesktopWindow and GetObjectType. They take any number.
    unsafe {
        let window = transmute::<usize, unsafe extern "system" fn(usize) -> usize>(window_of)(canvas);
        if window == 0 {
            // Made for a whole screen, and not only for a picture in memory.
            return transmute::<usize, unsafe extern "system" fn(usize) -> u32>(kind_of)(canvas) == A_WINDOW;
        }
        window == transmute::<usize, unsafe extern "system" fn() -> usize>(desktop)()
    }
}

/// # Safety
/// Only with arguments that the call really has.
unsafe fn is_wanted(when: When, args: *const usize) -> bool {
    // SAFETY: the table was checked by a test.
    let arg = |index: u8| unsafe { *args.add(usize::from(index)) };
    let is_other = |index: u8| arg(index) as isize != nt::SELF;
    match when {
        When::Always => true,
        When::Other(process) => is_other(process),
        When::OtherOrRunnable(process, protection) => is_other(process) || arg(protection) & 0xf0 != 0,
        When::OneOf(index, codes) => codes.contains(&(arg(index) as u32)),
        When::Screen(canvas) => is_screen(arg(canvas)),
    }
}

fn add_wide(text: &mut Text, arg: usize, address: usize) {
    add_until_zero::<2>(text, arg, address);
}

/// Text whose length is not known. It is read in pieces that never reach into the next page.
fn add_until_zero<const WIDTH: usize>(text: &mut Text, arg: usize, address: usize) {
    const MOST: usize = 1024;
    // A small number in place of a pointer is a number.
    if address < 0x10000 {
        return;
    }
    let mut length = 0;
    let mut piece = MaybeUninit::<[u8; 128]>::uninit();
    while length < MOST {
        let at = address + length;
        let to_page = 4096 - (at & 4095);
        let size = if to_page < 128 { to_page } else { 128 };
        // SAFETY: never more than the piece has room for.
        let bytes = unsafe {
            if !peek(at, piece.as_mut_ptr().cast(), size) {
                break;
            }
            core::slice::from_raw_parts(piece.as_ptr().cast::<u8>(), size)
        };
        if let Some(end) = bytes.chunks_exact(WIDTH).position(|letter| letter.iter().all(|byte| *byte == 0)) {
            length += end * WIDTH;
            break;
        }
        length += size;
    }
    text.add(arg, address, length);
}

fn add_unicode(text: &mut Text, arg: usize, address: usize) {
    if let Some([length, pointer]) = peek_words::<2>(address) {
        text.add(arg, pointer, length & 0xffff);
    }
}

const WORD: usize = size_of::<usize>();

/// What has to be read before the call, because the app may use its memory for something else during it.
fn before(kind: Kind, index: usize, args: &[usize], noted: &mut u64, text: &mut Text) {
    let Some(value) = args.get(index).copied() else { return };
    match kind {
        Kind::Skip | Kind::NewHandle | Kind::NewProcess | Kind::Number32 | Kind::Status | Kind::Addresses => {}
        Kind::Number | Kind::Hex => *noted = u64::from(value as u32),
        Kind::Long | Kind::Address => *noted = value as u64,
        // Handles are small numbers, but -1 and -2 stand for this process and thread.
        Kind::Handle => *noted = value as isize as i64 as u64,
        Kind::Size => *noted = peek_words::<1>(value).map_or(0, |[size]| size as u64),
        Kind::Object => {
            if let Some([_, root, name]) = peek_words::<3>(value) {
                *noted = root as u64;
                add_unicode(text, index, name);
            }
        }
        Kind::Unicode => add_unicode(text, index, value),
        Kind::Wide => add_wide(text, index, value),
        Kind::Ansi => add_until_zero::<1>(text, index, value),
        Kind::Guid => text.add(index, value, 16),
        Kind::Parameters => {
            let place = if WORD == 8 { 0x60 } else { 0x38 };
            add_unicode(text, index, value + place);
            add_unicode(text, index, value + place + 2 * WORD);
        }
        Kind::FileChange => match args.get(4) {
            Some(13 | 64) => {
                let mut flags = 0u8;
                // SAFETY: one byte for one byte.
                unsafe { peek(value, &raw mut flags, 1) };
                *noted = u64::from(flags);
            }
            _ => {
                if let Some([_, root, length]) = peek_words::<3>(value) {
                    *noted = root as u64;
                    text.add(index, value + 2 * WORD + 4, length & 0xffff);
                }
            }
        },
        Kind::Socket => {
            const NAMES_AN_ADDRESS: [usize; 3] = [0x12003, 0x12007, 0x120c7];
            const SENDS: [usize; 2] = [0x1201f, 0x12023];
            let (code, length) = (args.get(5).copied().unwrap_or(0), args.get(7).copied().unwrap_or(0) & 0xffff_ffff);
            if NAMES_AN_ADDRESS.contains(&code) {
                text.add(index, value, if length > 64 { 64 } else { length });
            } else if SENDS.contains(&code)
                && let Some([list, count]) = peek_words::<2>(value)
            {
                let mut sum = 0u64;
                let count = count & 0xffff_ffff;
                for place in 0..if count > 16 { 16 } else { count } {
                    if let Some([length]) = peek_words::<1>(list + place * 2 * WORD) {
                        sum += length as u64 & 0xffff_ffff;
                    }
                }
                *noted = sum;
            }
        }
    }
}

/// What the call has filled in.
fn after(kind: Kind, index: usize, value: usize, result: usize, noted: &mut u64, text: &mut Text) {
    let is_done = result as i32 >= 0;
    match kind {
        Kind::NewHandle if is_done => *noted = peek_words::<1>(value).map_or(0, |[handle]| handle as u64),
        Kind::NewProcess if is_done => {
            if let Some([handle]) = peek_words::<1>(value) {
                *noted = (handle as u64) << 32 | u64::from(process_of(handle as isize));
            }
        }
        Kind::Number32 => {
            let mut number = 0u32;
            // SAFETY: four bytes for four bytes.
            if value != 0 && unsafe { peek(value, (&raw mut number).cast(), 4) } {
                *noted = u64::from(number);
            }
        }
        // ADDRINFO: four numbers, then the length of the address, a name, the address, and the next one.
        Kind::Addresses if result == 0 => {
            const MOST: usize = 8;
            let mut next = peek_words::<1>(value).map_or(0, |[first]| first);
            for _ in 0..MOST {
                let Some([length, _, address, after]) = peek_words::<4>(next + 16).filter(|_| next != 0) else { break };
                text.add(index, address, if length > 28 { 28 } else { length });
                next = after;
            }
        }
        // While it is not finished there is nothing in it yet.
        Kind::Status if result == 0 => *noted = peek_words::<2>(value).map_or(0, |[_, amount]| amount as u64),
        _ => {}
    }
}

fn process_of(handle: isize) -> u32 {
    // PROCESS_BASIC_INFORMATION: …, number, parent.
    let mut about = [0usize; 6];
    // SAFETY: as large as Windows wants it.
    let status = unsafe { nt::NtQueryInformationProcess(handle, 0, about.as_mut_ptr().cast(), size_of_val(&about) as u32, ptr::null_mut()) };
    if status < 0 { 0 } else { about[4] as u32 }
}

/// The call that a process ends with. First without a process, which ends its other threads, and then for itself.
const END: usize = {
    let mut index = 0;
    while index < SPECS.len() && !(SPECS[index].is_early && SPECS[index].args.len() == 2) {
        index += 1;
    }
    index
};
static HAS_ENDED: AtomicUsize = AtomicUsize::new(0);

/// Every watched call comes through here.
///
/// # Safety
/// Called by `residue_enter` with the arguments of the function that `index` stands for.
unsafe extern "system" fn dispatch(args: *mut usize, index: usize) -> usize {
    // On 32 bits the number is all there is, on 64 bits the upper half is not set.
    let index = index & 0xffff;
    let (Some(spec), Some(hook)) = (SPECS.get(index), HOOKS.get(index)) else { return 0 };
    let original = hook.original.load(Relaxed);
    let count = spec.args.len();
    // SAFETY: this many arguments were passed.
    let listener = ring::watching().filter(|_| unsafe { is_wanted(spec.when, args) });
    let Some(shared) = listener else {
        // SAFETY: nothing was changed.
        return unsafe { pass_on(original, args, count) };
    };
    let mut noted = [0u64; MOST_ARGS];
    let mut text = Text::new();
    {
        // SAFETY: as above. Nobody writes to them until the call is made.
        let given = unsafe { core::slice::from_raw_parts(args, count) };
        for (index, ((_, kind), noted)) in spec.args.iter().zip(&mut noted).enumerate() {
            before(*kind, index, given, noted, &mut text);
        }
    }
    let mut frames = [0usize; MOST_FRAMES + 4];
    let mut frame_count = 0;
    if spec.has_stack {
        // SAFETY: the array has room for as many.
        let found = usize::from(unsafe { nt::RtlCaptureStackBackTrace(0, frames.len() as u32, frames.as_mut_ptr(), ptr::null_mut()) });
        let own = OWN.load(Relaxed);
        // On 32 bits Windows goes from frame to frame, and the one who called directly has none of ours.
        #[cfg(target_arch = "x86")]
        if let Some(free) = frames.first_mut() {
            // SAFETY: the place to return to lies right before the arguments. The first frame found is always our own.
            *free = unsafe { args.sub(1).read() };
        }
        for place in 0..frames.len() {
            let Some(frame) = frames.get(place).copied().filter(|frame| place < found && *frame != 0 && frame.wrapping_sub(own) > OWN_SIZE) else { continue };
            if frame_count < MOST_FRAMES && let Some(free) = frames.get_mut(frame_count) {
                *free = frame;
                frame_count += 1;
            }
        }
    }
    let start = nt::now();
    let frames = frames.as_ptr();
    if spec.is_early {
        ring::write(shared, &Call { spec: index as u16, start, end: 0, result: 0, args: &noted, count, frames, frame_count, text: &text });
        // SAFETY: this call has two arguments.
        if index == END && matches!(unsafe { args.read() } as isize, 0 | nt::SELF) && HAS_ENDED.swap(1, Relaxed) == 0 {
            // Its memory is looked at while it is still whole.
            ring::ask(shared, process_of(nt::SELF));
        }
        // SAFETY: nothing was changed.
        return unsafe { pass_on(original, args, count) };
    }
    let is_new_process = spec.args.first().is_some_and(|(_, kind)| *kind == Kind::NewProcess);
    let result = if is_new_process {
        // SAFETY: this call has eleven arguments.
        unsafe { start_child(shared, original, args, count) }
    } else {
        // SAFETY: nothing was changed.
        unsafe { pass_on(original, args, count) }
    };
    let end = nt::now();
    for (index, ((_, kind), noted)) in spec.args.iter().zip(&mut noted).enumerate() {
        // SAFETY: one of the arguments that were passed.
        after(*kind, index, unsafe { *args.add(index) }, result, noted, &mut text);
    }
    ring::write(shared, &Call { spec: index as u16, start, end, result: result as u64, args: &noted, count, frames, frame_count, text: &text });
    result
}

/// The child does not begin before Residue had a look at it.
///
/// # Safety
/// `args` must be the ones of NtCreateUserProcess.
unsafe fn start_child(shared: &Shared, original: usize, args: *mut usize, count: usize) -> usize {
    const FLAGS: usize = 7;
    const SUSPENDED: usize = 1;
    // SAFETY: it has eleven arguments, and they lie in memory that belongs to this call.
    unsafe {
        let flags = args.add(FLAGS).read();
        args.add(FLAGS).write(flags | SUSPENDED);
        let result = pass_on(original, args, count);
        args.add(FLAGS).write(flags);
        if result as i32 >= 0 {
            if let Some([process]) = peek_words::<1>(args.read()) {
                match process_of(process as isize) {
                    0 => {}
                    id => ring::ask(shared, id),
                }
            }
            if flags & SUSPENDED == 0 && let Some([thread]) = peek_words::<1>(args.add(1).read()) {
                nt::NtResumeThread(thread as isize, ptr::null_mut());
            }
        }
        result
    }
}
