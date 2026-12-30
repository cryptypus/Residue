//! Puts the probe into an app and reads what it writes. An app that does not allow it is left alone.

use std::{
    ffi::c_void,
    io,
    path::Path,
    ptr, slice,
    sync::atomic::{AtomicU32, Ordering::{Acquire, Relaxed, Release}},
    time::{Duration, Instant},
};

use residue_core::record::{Call, parse};
use residue_wire::{COMPLETE, FILLER, HEADER, MAGIC, RING, SIGN, SPECS, Shared, WHOLE, answer, hooked, state};
use windows::{
    Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS, ProcessBasicInformation},
    Win32::{
        Foundation::{DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
        Security::{GetTokenInformation, IsTokenRestricted, TOKEN_QUERY, TokenIsAppContainer},
        System::{
            Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory},
            Memory::*,
            ProcessStatus::GetMappedFileNameW,
            SystemServices::{PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY, PROCESS_MITIGATION_DYNAMIC_CODE_POLICY},
            Threading::*,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR, s, w},
};

use crate::handle::{Owned, from_wide, wide};

/// Why an app is only watched from the outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Windows protects it, also from administrators.
    IsProtected,
    /// It lets no foreign code in.
    IsClosed,
    /// It runs in a container that cannot read our files.
    IsContained,
    /// It has more rights than we do.
    NeedsRights,
    HasEnded,
    /// The probe for this kind of program is not here.
    NoProbe,
    /// By another watch, or another Residue.
    IsWatched,
    /// The probe of another version is still in it. It cannot be taken out while the app runs.
    IsOld,
    Failed,
}

/// The probes, next to our own program.
#[derive(Debug, Clone)]
pub struct Probes {
    pub for_64: Option<String>,
    pub for_32: Option<String>,
}

impl Probes {
    pub fn in_folder(folder: &Path) -> Self {
        let find = |name: &str| Some(folder.join(name)).filter(|file| file.is_file()).map(|file| file.to_string_lossy().into_owned());
        Self { for_64: find("residue-probe64.dll"), for_32: find("residue-probe32.dll") }
    }
}

/// A view of memory that is shared with one app.
struct View(MEMORY_MAPPED_VIEW_ADDRESS);

// SAFETY: it is plain memory, everything in it is read and written with atomics or copied.
unsafe impl Send for View {}
// SAFETY: as above. Only one thread reads the ring, because that needs `&mut Probe`.
unsafe impl Sync for View {}

impl View {
    fn shared(&self) -> &Shared {
        // SAFETY: mapped with at least this size until dropped, and all fields are atomic.
        unsafe { &*self.0.Value.cast::<Shared>() }
    }

    fn ring(&self) -> *mut u8 {
        // SAFETY: the ring begins right after the header.
        unsafe { self.0.Value.cast::<u8>().add(HEADER) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: mapped by us and not used any more.
        let _ = unsafe { UnmapViewOfFile(self.0) };
    }
}

/// A process that was made but does not run yet.
pub struct Sleeping {
    pub id: u32,
    thread: Owned,
}

impl Sleeping {
    /// Starts a program so that not even its first instruction has run.
    pub fn new(program: &str, words: &str) -> io::Result<Self> {
        Self::new_in(program, words, Path::new(program).parent().unwrap_or(Path::new("")))
    }

    /// `folder` is where it works.
    pub fn new_in(program: &str, words: &str, folder: &Path) -> io::Result<Self> {
        let mut line = wide(format!("\"{program}\" {words}").trim_end());
        let folder = HSTRING::from(folder.as_os_str());
        let about = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
        let mut made = PROCESS_INFORMATION::default();
        // SAFETY: the line is writable and ends with a zero, as Windows wants it. Both handles become ours.
        unsafe {
            CreateProcessW(&HSTRING::from(program), Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_SUSPENDED | CREATE_NEW_CONSOLE, None, &folder, &raw const about, &raw mut made)?;
            drop(Owned(made.hProcess));
        }
        Ok(Self { id: made.dwProcessId, thread: Owned(made.hThread) })
    }

    /// It was never awake, so nothing is lost.
    pub fn end(self) {
        // SAFETY: the process was made here and has not run yet.
        unsafe {
            if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, self.id).map(Owned) {
                let _ = TerminateProcess(process.0, 1);
            }
        }
    }

    pub fn wake(self) {
        // SAFETY: our own thread handle.
        unsafe { ResumeThread(self.thread.0) };
    }
}

pub struct Probe {
    pub id: u32,
    process: Owned,
    view: View,
    tail: u64,
    bytes: Vec<u8>,
    /// Since when a record is waited for that somebody began and did not finish.
    waiting: Option<Instant>,
    /// Records that were damaged, or whose writer was ended in between.
    broken: u64,
}

fn query<T: Default>(process: HANDLE, class: i32) -> Option<T> {
    let mut answer = T::default();
    // SAFETY: the size is the one of our variable. Windows refuses if it is wrong.
    unsafe { NtQueryInformationProcess(process, PROCESSINFOCLASS(class), (&raw mut answer).cast(), size_of::<T>() as u32, ptr::null_mut()) }.is_ok().then_some(answer)
}

pub(crate) fn is_32(process: HANDLE) -> bool {
    const WOW64_INFORMATION: i32 = 26;
    query::<usize>(process, WOW64_INFORMATION).is_some_and(|block| block != 0)
}

pub(crate) fn is_protected(process: HANDLE) -> bool {
    const PROTECTION: i32 = 61;
    query::<u8>(process, PROTECTION).is_some_and(|level| level != 0)
}

fn check(process: HANDLE) -> Result<(), Refusal> {
    if is_protected(process) {
        return Err(Refusal::IsProtected);
    }
    // SAFETY: each structure is as large as claimed.
    unsafe {
        let mut signature = PROCESS_MITIGATION_BINARY_SIGNATURE_POLICY::default();
        let mut code = PROCESS_MITIGATION_DYNAMIC_CODE_POLICY::default();
        let _ = GetProcessMitigationPolicy(process, ProcessSignaturePolicy, (&raw mut signature).cast(), size_of_val(&signature));
        let _ = GetProcessMitigationPolicy(process, ProcessDynamicCodePolicy, (&raw mut code).cast(), size_of_val(&code));
        // Only signed by Microsoft or from the Store; no new code at all.
        if signature.Anonymous.Flags & 3 != 0 || code.Anonymous.Flags & 1 != 0 {
            return Err(Refusal::IsClosed);
        }
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &raw mut token).map_err(|_| Refusal::NeedsRights)?;
        let token = Owned(token);
        let (mut is_contained, mut size) = (0u32, 0);
        let _ = GetTokenInformation(token.0, TokenIsAppContainer, Some((&raw mut is_contained).cast()), 4, &raw mut size);
        if is_contained != 0 || IsTokenRestricted(token.0).is_ok() {
            return Err(Refusal::IsContained);
        }
    }
    Ok(())
}

fn read<const N: usize>(process: HANDLE, address: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    // SAFETY: the buffer is as large as claimed.
    unsafe { ReadProcessMemory(process, address as *const c_void, bytes.as_mut_ptr().cast(), N, None) }.is_ok().then_some(bytes)
}

fn read_many(process: HANDLE, address: u64, length: usize) -> Option<Vec<u8>> {
    let mut bytes = vec![0; length];
    // SAFETY: as above.
    unsafe { ReadProcessMemory(process, address as *const c_void, bytes.as_mut_ptr().cast(), length, None) }.is_ok().then_some(bytes)
}

fn read_word(process: HANDLE, address: u64) -> Option<u32> {
    read(process, address).map(u32::from_le_bytes)
}

fn write(process: HANDLE, address: u64, bytes: &[u8]) -> bool {
    // SAFETY: the buffer is as large as claimed.
    unsafe { WriteProcessMemory(process, address as *const c_void, bytes.as_ptr().cast(), bytes.len(), None) }.is_ok()
}

/// Places in the header of a program that is loaded in another process.
struct Image {
    base: u64,
    /// The list of directories.
    directories: u64,
    count: u32,
    size: u32,
    is_64: bool,
}

impl Image {
    fn of(process: HANDLE, base: u64) -> Option<Self> {
        if read::<2>(process, base)? != *b"MZ" {
            return None;
        }
        let header = base + u64::from(read_word(process, base + 0x3c)?);
        if read::<4>(process, header)? != *b"PE\0\0" {
            return None;
        }
        let is_64 = read::<2>(process, header + 24)? == [0x0b, 0x02];
        let directories = header + 24 + if is_64 { 112 } else { 96 };
        Some(Self { base, directories, count: read_word(process, directories - 4)?, size: read_word(process, header + 24 + 56)?, is_64 })
    }

    fn directory(&self, process: HANDLE, index: u32) -> Option<(u32, u32)> {
        let at = self.directories + u64::from(index) * 8;
        if index >= self.count { None } else { Some((read_word(process, at)?, read_word(process, at + 4)?)) }
    }

    fn export(&self, process: HANDLE, name: &str) -> Option<u64> {
        const MOST: u32 = 20_000;
        let (list, _) = self.directory(process, 0).filter(|(list, _)| *list != 0)?;
        let list = read_many(process, self.base + u64::from(list), 40)?;
        let word = |at: usize| list.get(at..).and_then(<[u8]>::first_chunk).map(|bytes| u32::from_le_bytes(*bytes));
        let (count, functions, names, places) = (word(24)?.min(MOST), word(28)?, word(32)?, word(36)?);
        let names = read_many(process, self.base + u64::from(names), count as usize * 4)?;
        let place = names.chunks_exact(4).position(|at| {
            let at = u32::from_le_bytes([at[0], at[1], at[2], at[3]]);
            read_many(process, self.base + u64::from(at), name.len() + 1).is_some_and(|text| text.strip_suffix(b"\0") == Some(name.as_bytes()))
        })?;
        let place = u16::from_le_bytes(read(process, self.base + u64::from(places) + place as u64 * 2)?);
        Some(self.base + u64::from(read_word(process, self.base + u64::from(functions) + u64::from(place) * 4)?))
    }
}

/// Where a library is loaded in another process.
fn module(process: HANDLE, name: &str, is_32: bool) -> Option<Image> {
    let mut at = 0usize;
    let ending = format!("\\{}", name.to_lowercase());
    loop {
        let mut about = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: the size is the one of our variable.
        if unsafe { VirtualQueryEx(process, Some(at as *const c_void), &raw mut about, size_of_val(&about)) } == 0 {
            return None;
        }
        if about.Type == MEM_IMAGE && about.BaseAddress == about.AllocationBase {
            let mut path = [0u16; 1024];
            // SAFETY: the buffer says its own length.
            unsafe { GetMappedFileNameW(process, about.BaseAddress, &mut path) };
            if from_wide(&path).to_lowercase().ends_with(&ending)
                && let Some(image) = Image::of(process, about.BaseAddress as u64).filter(|image| image.is_64 != is_32)
            {
                return Some(image);
            }
        }
        at = (about.BaseAddress as usize).checked_add(about.RegionSize)?;
    }
}

/// Runs one function in the app and waits for it.
fn call(process: HANDLE, function: u64, argument: u64) -> Option<u32> {
    // SAFETY: the function was looked up in the app itself and takes one argument.
    unsafe {
        let start = std::mem::transmute::<usize, unsafe extern "system" fn(*mut c_void) -> u32>(function as usize);
        let thread = Owned(CreateRemoteThread(process, None, 0, Some(start), Some(argument as *const c_void), 0, None).ok()?);
        if WaitForSingleObject(thread.0, 10_000) != WAIT_OBJECT_0 {
            return None;
        }
        let mut code = 0;
        GetExitCodeThread(thread.0, &raw mut code).ok()?;
        Some(code)
    }
}

/// Memory of the app that is given back when it is no longer needed.
struct Lent(HANDLE, *mut c_void);

impl Lent {
    fn new(process: HANDLE, bytes: &[u8]) -> Option<Self> {
        // SAFETY: Windows chooses the place.
        let at = unsafe { VirtualAllocEx(process, None, bytes.len(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        let lent = (!at.is_null()).then_some(Self(process, at))?;
        write(process, at as u64, bytes).then_some(lent)
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // SAFETY: made by `new`, and nobody in the app knows of it.
        let _ = unsafe { VirtualFreeEx(self.0, self.1, 0, MEM_RELEASE) };
    }
}

impl Probe {
    /// For a process that has not begun: the probe is the first library it loads.
    pub fn before_start(id: u32, probes: &Probes) -> Result<Self, Refusal> {
        let (probe, file, handle) = Self::prepare(id, probes)?;
        let process = probe.process.0;
        let is_first = put_first(process, &file, handle, probe.view.shared());
        if !is_first {
            // Programs for .NET and unusual ones: loaded before the begin, but after what the program needs itself.
            // SAFETY: a name that every version of Windows has. It lies at the same place in every process.
            let load = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(w!("kernel32.dll")).ok().and_then(|library| windows::Win32::System::LibraryLoader::GetProcAddress(library, s!("LoadLibraryW"))) };
            if is_32(process) {
                return Err(Refusal::Failed);
            }
            probe.load(load.ok_or(Refusal::Failed)? as *const () as u64, &file, handle)?;
        }
        Ok(probe)
    }

    /// For an app that runs already. What it did before stays unknown.
    pub fn join(id: u32, probes: &Probes) -> Result<Self, Refusal> {
        let (probe, file, handle) = Self::prepare(id, probes)?;
        let process = probe.process.0;
        // One that has only just begun does not have its first libraries yet.
        const PATIENCE: Duration = Duration::from_secs(2);
        let since = Instant::now();
        let load = loop {
            if let Some(load) = module(process, "kernel32.dll", is_32(process)).and_then(|library| library.export(process, "LoadLibraryW")) {
                break load;
            }
            if since.elapsed() > PATIENCE {
                return Err(Refusal::Failed);
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        // SAFETY: only asks.
        let has_ended = || unsafe { WaitForSingleObject(process, 0) } == WAIT_OBJECT_0;
        probe.load(load, &file, handle).map_err(|why| if has_ended() { Refusal::HasEnded } else { why })?;
        Ok(probe)
    }

    fn load(&self, load: u64, file: &str, handle: u64) -> Result<(), Refusal> {
        let process = self.process.0;
        let name = Path::new(file).file_name().and_then(|name| name.to_str()).ok_or(Refusal::Failed)?;
        let path: Vec<u8> = wide(file).into_iter().flat_map(u16::to_le_bytes).collect();
        let path = Lent::new(process, &path).ok_or(Refusal::Failed)?;
        if call(process, load, path.1 as u64).is_none() {
            // It may still read the path.
            std::mem::forget(path);
            return Err(Refusal::Failed);
        }
        let begin = module(process, name, is_32(process)).and_then(|library| library.export(process, "residue_begin")).ok_or(Refusal::IsClosed)?;
        match call(process, begin, handle) {
            Some(answer::READY) if self.view.shared().state.load(Acquire) == state::READY => Ok(()),
            Some(answer::BUSY) => Err(Refusal::IsWatched),
            Some(answer::OTHER) => Err(Refusal::IsOld),
            _ => Err(Refusal::IsClosed),
        }
    }

    fn prepare(id: u32, probes: &Probes) -> Result<(Self, String, u64), Refusal> {
        let access = PROCESS_QUERY_INFORMATION | PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_CREATE_THREAD | PROCESS_DUP_HANDLE | PROCESS_SYNCHRONIZE;
        // SAFETY: only asks.
        let limited = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.map(Owned).map_err(|_| Refusal::HasEnded)?;
        if is_protected(limited.0) {
            return Err(Refusal::IsProtected);
        }
        // SAFETY: the handle becomes ours.
        let process = unsafe { OpenProcess(access, false, id) }.map(Owned).map_err(|_| Refusal::NeedsRights)?;
        check(process.0)?;
        let file = if is_32(process.0) { &probes.for_32 } else { &probes.for_64 }.clone().ok_or(Refusal::NoProbe)?;
        // SAFETY: memory without a name, so that nobody else can open it. Its handle and view are closed when dropped.
        let (section, view) = unsafe {
            let section = Owned(CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, WHOLE as u32, PCWSTR::null()).map_err(|_| Refusal::Failed)?);
            let view = MapViewOfFile(section.0, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, WHOLE);
            if view.Value.is_null() {
                return Err(Refusal::Failed);
            }
            (section, View(view))
        };
        let shared = view.shared();
        shared.beat.store(interrupt_time(), Release);
        shared.is_on.store(1, Release);
        shared.magic.store(MAGIC, Release);
        let mut theirs = HANDLE::default();
        // SAFETY: both processes are open. The app only gets the right to use this memory.
        unsafe { DuplicateHandle(GetCurrentProcess(), section.0, process.0, &raw mut theirs, (FILE_MAP_READ | FILE_MAP_WRITE).0, false, DUPLICATE_HANDLE_OPTIONS(0)) }.map_err(|_| Refusal::Failed)?;
        Ok((Self { id, process, view, tail: 0, bytes: Vec::new(), waiting: None, broken: 0 }, file, theirs.0 as u64))
    }

    /// Says that somebody still listens. Without it the probe lets everything through after a few seconds.
    pub fn beat(&self) {
        self.view.shared().beat.store(interrupt_time(), Relaxed);
    }

    /// The probe stays in the app until it ends, but does nothing any more.
    pub fn end(&self) {
        self.view.shared().is_on.store(0, Release);
    }

    /// Children that wait for their probe.
    pub fn asks(&self) -> Vec<(usize, u32)> {
        let asks = &self.view.shared().asks;
        asks.iter().enumerate().filter_map(|(index, ask)| {
            let process = ask.process.load(Acquire);
            if process == 0 {
                // The number can come again, for another child.
                ask.answered.store(0, Release);
                return None;
            }
            (ask.answered.load(Acquire) != process).then_some((index, process))
        }).collect()
    }

    /// Memory in the app that belongs to the probe.
    pub fn rooms(&self) -> Vec<u64> {
        self.view.shared().rooms.iter().map(|room| room.load(Acquire)).filter(|room| *room != 0).collect()
    }

    pub fn answer(&self, ask: usize, process: u32) {
        if let Some(ask) = self.view.shared().asks.get(ask) {
            ask.answered.store(process, Release);
        }
    }

    /// Calls that were not written down because we were too slow, or that were damaged.
    pub fn lost(&self) -> u64 {
        self.view.shared().lost.load(Relaxed) + self.broken
    }

    pub fn is_32(&self) -> bool {
        is_32(self.process.0)
    }

    /// Whether the probe has begun. Before the first instruction of the app it has not.
    pub fn is_ready(&self) -> bool {
        self.view.shared().state.load(Acquire) == state::READY
    }

    pub fn is_refused(&self) -> bool {
        self.view.shared().state.load(Acquire) == state::REFUSED
    }

    /// Calls of loaded libraries that could not be watched.
    pub fn unwatched(&self) -> Vec<&'static str> {
        SPECS.iter().zip(&self.view.shared().hooked).filter(|(_, state)| matches!(state.load(Acquire), hooked::UNKNOWN_CODE | hooked::MISSING)).map(|(spec, _)| spec.name).collect()
    }

    pub fn watched(&self) -> usize {
        self.view.shared().hooked.iter().filter(|state| state.load(Acquire) == hooked::YES).count()
    }

    /// The code it ended with, once it has.
    pub fn exit(&self) -> Option<u32> {
        let mut code = 0;
        // SAFETY: our own handle.
        unsafe { (WaitForSingleObject(self.process.0, 0) == WAIT_OBJECT_0 && GetExitCodeProcess(self.process.0, &raw mut code).is_ok()).then_some(code) }
    }

    /// Reads what is there, up to about `most` bytes. Returns how many were read.
    pub fn read(&mut self, most: usize, mut each: impl FnMut(&Call)) -> usize {
        const PATIENCE: Duration = Duration::from_secs(2);
        let head = self.view.shared().head.load(Acquire);
        let mut taken = 0;
        while self.tail < head && taken < most {
            let offset = self.tail as usize & (RING - 1);
            // SAFETY: the offset lies in the ring, and every record begins at a multiple of 8.
            let state = unsafe { (*self.view.ring().add(offset).cast::<AtomicU32>()).load(Acquire) };
            let size = (state & !COMPLETE) as usize;
            if state & COMPLETE == 0 {
                // Somebody is about to finish it. A thread that was ended in between never will.
                let since = *self.waiting.get_or_insert_with(Instant::now);
                let is_hopeless = self.exit().is_some() || since.elapsed() > PATIENCE && head - self.tail > RING as u64 / 4;
                if is_hopeless {
                    self.skip_to(head);
                }
                break;
            }
            self.waiting = None;
            if size < 8 || size % 8 != 0 || size > RING - offset || self.tail + size as u64 > head {
                self.skip_to(head);
                break;
            }
            self.bytes.clear();
            // SAFETY: `size` bytes from `offset` lie in the ring. They are ours until the tail has moved on.
            unsafe {
                let at = self.view.ring().add(offset);
                self.bytes.extend_from_slice(slice::from_raw_parts(at, size));
                ptr::write_bytes(at, 0, size);
            }
            if u16::from_le_bytes([self.bytes[4], self.bytes[5]]) != FILLER {
                match parse(&self.bytes, self.tail) {
                    Some(call) => each(&call),
                    None => self.broken += 1,
                }
            }
            self.tail += size as u64;
            taken += size;
            self.view.shared().tail.store(self.tail, Release);
        }
        taken
    }

    /// Gives up on everything up to there.
    fn skip_to(&mut self, head: u64) {
        self.broken += 1;
        self.waiting = None;
        let count = (head.saturating_sub(self.tail) as usize).min(RING);
        for step in (0..count).step_by(8) {
            // SAFETY: within the ring.
            unsafe { self.view.ring().add((self.tail as usize + step) & (RING - 1)).cast::<u64>().write_volatile(0) };
        }
        self.tail = head;
        self.view.shared().tail.store(head, Release);
    }
}

/// The interrupt time of Windows, read from the same place as the probe does.
fn interrupt_time() -> u64 {
    const TIME: *const u64 = 0x7ffe_0008 as *const u64;
    // SAFETY: Windows shows this page to every process, and on 64 bits the number is read in one piece.
    unsafe { TIME.read_volatile() }
}

pub fn ticks() -> u64 {
    let mut time = 0;
    // SAFETY: only writes to our variable.
    let _ = unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&raw mut time) };
    time as u64
}

pub fn ticks_per_second() -> u64 {
    let mut count = 0;
    // SAFETY: only writes to our variable.
    let _ = unsafe { windows::Win32::System::Performance::QueryPerformanceFrequency(&raw mut count) };
    count.max(1) as u64
}

/// Makes the probe the first entry in the program's list of imports. Windows then loads it before anything else runs.
/// The probe puts the header back as soon as it is there. Nothing is changed on disk.
fn put_first(process: HANDLE, file: &str, handle: u64, shared: &Shared) -> bool {
    const IMPORTS: u32 = 1;
    const BOUND: u32 = 11;
    const NET: u32 = 14;
    const ENTRY: usize = 20;
    const MOST: usize = 4096;
    let attempt = || -> Option<()> {
        // Names in this list have only one byte for each letter.
        if !file.is_ascii() {
            return None;
        }
        // Status, block, …, number, parent.
        let [_, block, ..] = query::<[u64; 6]>(process, ProcessBasicInformation.0)?;
        let base = u64::from_le_bytes(read(process, block + 16)?);
        let image = Image::of(process, base)?;
        if image.directory(process, NET).is_some_and(|(at, _)| at != 0) {
            return None;
        }
        let (imports, _) = image.directory(process, IMPORTS)?;
        let mut entries = Vec::new();
        // Left from the inside.
        #[allow(clippy::while_immutable_condition)]
        while imports != 0 {
            let entry: [u8; ENTRY] = read(process, base + u64::from(imports) + entries.len() as u64)?;
            // The list ends with an entry that names nothing.
            if entry[12..16] == [0; 4] {
                break;
            }
            entries.extend(entry);
            if entries.len() > MOST * ENTRY {
                return None;
            }
        }
        let width = if image.is_64 { 8 } else { 4 };
        let list = 16 + ENTRY + entries.len() + ENTRY;
        let lookups = list.next_multiple_of(16);
        let names = lookups + 4 * width;
        let function = b"\0\0residue_begin\0";
        let path = names + function.len().next_multiple_of(2);
        let size = path + file.len() + 1;
        // Everything in the list is a distance from the program, and it can only point forwards.
        let mut at = (base + u64::from(image.size)).next_multiple_of(0x10000);
        let last = if image.is_64 { base + 0x7000_0000 } else { 0x7fff_0000 };
        let block = loop {
            if at >= last {
                return None;
            }
            // SAFETY: Windows only gives out what is free.
            let block = unsafe { VirtualAllocEx(process, Some(at as *const c_void), size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
            if !block.is_null() {
                break block as u64;
            }
            at += 0x10000;
        };
        let distance = |place: usize| ((block - base) as u32 + place as u32).to_le_bytes();
        let mut bytes = Vec::with_capacity(size);
        bytes.extend(SIGN.to_le_bytes());
        bytes.extend(handle.to_le_bytes());
        for part in [distance(lookups), [0; 4], [0; 4], distance(path), distance(lookups + 2 * width)] {
            bytes.extend(part);
        }
        bytes.extend(entries);
        bytes.resize(lookups, 0);
        for _ in 0..2 {
            bytes.extend(distance(names));
            bytes.resize(bytes.len().next_multiple_of(width) + width, 0);
        }
        bytes.resize(names, 0);
        bytes.extend(function);
        bytes.resize(path, 0);
        bytes.extend(file.bytes().chain([0]));
        if !write(process, block, &bytes) {
            return None;
        }
        let mut changes = vec![(image.directories + u64::from(IMPORTS) * 8, u64::from(u32::from_le_bytes(distance(16))) | (list as u64 - 16) << 32)];
        if image.count > BOUND {
            changes.push((image.directories + u64::from(BOUND) * 8, 0));
        }
        for (index, (address, _)) in changes.iter().enumerate() {
            shared.fix[index][0].store(*address, Relaxed);
            shared.fix[index][1].store(u64::from_le_bytes(read(process, *address)?), Relaxed);
        }
        shared.fixes.store(changes.len() as u32, Release);
        for (address, new) in changes {
            let mut before = PAGE_PROTECTION_FLAGS::default();
            // SAFETY: the header of the program, which does not run yet.
            unsafe {
                VirtualProtectEx(process, address as *const c_void, 8, PAGE_READWRITE, &raw mut before).ok()?;
                let is_written = write(process, address, &new.to_le_bytes());
                let _ = VirtualProtectEx(process, address as *const c_void, 8, before, &raw mut before);
                is_written.then_some(())?;
            }
        }
        Some(())
    };
    attempt().is_some()
}
