//! What the probe in a watched app and Residue agree on: which calls are watched, and how they are written down in
//! memory that both see. The probe is built on its own, so this has no other parts.
#![no_std]

use core::sync::atomic::{AtomicU8, AtomicU32, AtomicU64};

/// What an argument is. It says what the probe writes down in place of a pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Of no interest, or something that is never written down, such as contents.
    Skip,
    /// 32 bits. The rest of its place on the stack can hold anything.
    Number,
    Hex,
    /// As wide as a pointer.
    Long,
    Address,
    Handle,
    /// Points to a handle that the call fills.
    NewHandle,
    /// Points to a process handle that the call fills. Written down as the handle in the upper half, and the number of the process.
    NewProcess,
    /// Points to a number of 32 bits, read after the call.
    Number32,
    /// Points to a number as wide as a pointer, read before the call.
    Size,
    /// Points to the result of input and output. Its amount is written down.
    Status,
    /// OBJECT_ATTRIBUTES: the folder or key it starts from, and a name.
    Object,
    /// UNICODE_STRING
    Unicode,
    Wide,
    Ansi,
    Guid,
    /// The parameters of a new process: its program and its command line.
    Parameters,
    /// What is set on a file: a new name, or a number. Depends on the last argument.
    FileChange,
    /// The first bytes for a socket. They hold an address or an amount.
    Socket,
    /// Points to a list of addresses that the call fills.
    Addresses,
}

/// Which calls are written down. Everything else would only be noise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Always,
    /// Only if this argument is another process.
    Other(u8),
    /// Only if this argument is another process, or that one makes memory executable.
    OtherOrRunnable(u8, u8),
    /// Only if this argument is one of these.
    OneOf(u8, &'static [u32]),
    /// Only if this argument is the screen, and not a window of the app.
    Screen(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// A call into the kernel. Its code has the same few bytes everywhere.
    Kernel,
    /// A function of a library. Its first instructions must be simple ones.
    Library,
}

#[derive(Debug, Clone, Copy)]
pub struct Spec {
    pub module: &'static str,
    pub name: &'static str,
    pub how: How,
    pub when: When,
    /// Written down before the call, because the handle is somebody else's afterwards or there is no afterwards.
    pub is_early: bool,
    /// Where the call came from costs time. The most frequent calls leave it out.
    pub has_stack: bool,
    pub args: &'static [(&'static str, Kind)],
}

pub const MOST_ARGS: usize = 14;
pub const MOST_FRAMES: usize = 12;
/// Bytes of names in one record. Longer ones are cut.
pub const MOST_TEXT: usize = 2400;

macro_rules! specs {
    ($($module:literal $how:ident { $($name:literal $when:expr, $early:literal $stack:literal ($($arg:literal $kind:ident),*);)* })*) => {
        &[$($(Spec { module: $module, name: $name, how: How::$how, when: $when, is_early: $early, has_stack: $stack, args: &[$(($arg, Kind::$kind)),*] },)*)*]
    };
}

use When::{Always, OneOf, Other, OtherOrRunnable, Screen};

/// Every watched call. The place in this list is its number in a record.
#[rustfmt::skip]
pub static SPECS: &[Spec] = specs! {
    "ntdll.dll" Kernel {
        // name, when, early, stack
        "NtCreateFile" Always, false true ("file" NewHandle, "access" Hex, "object" Object, "status" Status, "size" Skip, "attributes" Hex, "share" Number, "disposition" Number, "options" Hex, "ea" Skip, "eaLength" Skip);
        "NtOpenFile" Always, false true ("file" NewHandle, "access" Hex, "object" Object, "status" Status, "share" Number, "options" Hex);
        "NtReadFile" Always, false false ("file" Handle, "event" Skip, "routine" Skip, "context" Skip, "status" Status, "buffer" Skip, "length" Number, "offset" Skip, "key" Skip);
        "NtWriteFile" Always, false true ("file" Handle, "event" Skip, "routine" Skip, "context" Skip, "status" Status, "buffer" Skip, "length" Number, "offset" Skip, "key" Skip);
        "NtDeleteFile" Always, false true ("object" Object);
        "NtSetInformationFile" OneOf(4, &[10, 11, 13, 64, 65, 72]), false true ("file" Handle, "status" Skip, "change" FileChange, "length" Number, "class" Number);
        "NtClose" Always, true false ("handle" Handle);
        "NtDuplicateObject" Always, false true ("sourceProcess" Handle, "handle" Handle, "targetProcess" Handle, "newHandle" NewHandle, "access" Hex, "attributes" Hex, "options" Hex);
        "NtDeviceIoControlFile" OneOf(5, &[0x12003, 0x12007, 0x120c7, 0x1201f, 0x12017, 0x12023, 0x1201b]), false true ("socket" Handle, "event" Skip, "routine" Skip, "context" Skip, "status" Status, "code" Hex, "input" Socket, "inputLength" Number, "sent" Number, "outputLength" Skip);
        "NtCreateKey" Always, false true ("key" NewHandle, "access" Hex, "object" Object, "index" Skip, "class" Skip, "options" Hex, "disposition" Number32);
        "NtOpenKey" Always, false true ("key" NewHandle, "access" Hex, "object" Object);
        "NtOpenKeyEx" Always, false true ("key" NewHandle, "access" Hex, "object" Object, "options" Hex);
        "NtSetValueKey" Always, false true ("key" Handle, "value" Unicode, "index" Skip, "type" Number, "data" Skip, "size" Number);
        "NtQueryValueKey" Always, false false ("key" Handle, "value" Unicode, "class" Number, "data" Skip, "length" Number, "size" Number32);
        "NtDeleteKey" Always, false true ("key" Handle);
        "NtDeleteValueKey" Always, false true ("key" Handle, "value" Unicode);
        "NtRenameKey" Always, false true ("key" Handle, "name" Unicode);
        "NtCreateUserProcess" Always, false true ("process" NewProcess, "thread" NewHandle, "processAccess" Hex, "threadAccess" Hex, "processObject" Skip, "threadObject" Skip, "processFlags" Hex, "threadFlags" Hex, "parameters" Parameters, "info" Skip, "attributes" Skip);
        "NtOpenProcess" Always, false true ("handle" NewHandle, "access" Hex, "object" Skip, "process" Size);
        "NtTerminateProcess" Always, true true ("process" Handle, "code" Hex);
        "NtCreateThreadEx" Always, false true ("thread" NewHandle, "access" Hex, "object" Skip, "process" Handle, "start" Address, "argument" Address, "flags" Hex, "zeroBits" Skip, "stack" Skip, "stackLimit" Skip, "attributes" Skip);
        "NtOpenThread" Always, false true ("thread" NewHandle, "access" Hex, "object" Skip, "client" Skip);
        "NtSuspendThread" Always, false true ("thread" Handle, "count" Number32);
        "NtSetContextThread" Always, false true ("thread" Handle, "context" Skip);
        "NtQueueApcThread" Always, false true ("thread" Handle, "routine" Address, "argument1" Address, "argument2" Address, "argument3" Address);
        "NtQueueApcThreadEx" Always, false true ("thread" Handle, "reserve" Address, "routine" Address, "argument1" Address, "argument2" Address, "argument3" Address);
        "NtAllocateVirtualMemory" OtherOrRunnable(0, 5), false true ("process" Handle, "address" Size, "zeroBits" Skip, "size" Size, "type" Hex, "protection" Hex);
        "NtProtectVirtualMemory" OtherOrRunnable(0, 3), false true ("process" Handle, "address" Size, "size" Size, "protection" Hex, "before" Number32);
        "NtWriteVirtualMemory" Other(0), false true ("process" Handle, "address" Address, "buffer" Skip, "size" Long, "written" Skip);
        "NtReadVirtualMemory" Other(0), false true ("process" Handle, "address" Address, "buffer" Skip, "size" Long, "read" Skip);
        "NtMapViewOfSection" Other(1), false true ("section" Handle, "process" Handle, "address" Size, "zeroBits" Skip, "commit" Skip, "offset" Skip, "size" Size, "inherit" Skip, "type" Hex, "protection" Hex);
        "NtUnmapViewOfSection" Other(0), false true ("process" Handle, "address" Address);
        "NtLoadDriver" Always, false true ("service" Unicode);
        "NtCreateNamedPipeFile" Always, false true ("pipe" NewHandle, "access" Hex, "object" Object, "status" Status, "share" Number, "disposition" Number, "options" Hex, "type" Number, "readMode" Number, "completion" Number, "instances" Number, "inSize" Number, "outSize" Number, "timeout" Skip);
        "NtCreateMutant" Always, false true ("mutex" NewHandle, "access" Hex, "object" Object, "owned" Number);
    }
    "win32u.dll" Kernel {
        "NtUserOpenClipboard" Always, false true ("window" Address, "sequence" Skip);
        "NtUserEmptyClipboard" Always, false true ();
        "NtUserGetClipboardData" Always, false true ("format" Number, "info" Skip);
        "NtUserSetClipboardData" Always, false true ("format" Number, "data" Skip, "info" Skip);
        "NtUserSetWindowsHookEx" Always, false true ("module" Address, "name" Unicode, "thread" Number, "type" Number, "routine" Address, "flags" Number);
        "NtUserRegisterRawInputDevices" Always, false true ("devices" Skip, "count" Number, "size" Number);
        "NtUserSendInput" Always, false true ("count" Number, "input" Skip, "size" Skip);
        "NtUserPrintWindow" Always, false true ("window" Address, "canvas" Address, "flags" Hex);
        "NtGdiBitBlt" Screen(5), false true ("target" Address, "x" Number, "y" Number, "width" Number, "height" Number, "source" Address, "sourceX" Number, "sourceY" Number, "operation" Hex, "background" Skip, "flags" Skip);
        "NtGdiStretchBlt" Screen(5), false true ("target" Address, "x" Number, "y" Number, "width" Number, "height" Number, "source" Address, "sourceX" Number, "sourceY" Number, "sourceWidth" Number, "sourceHeight" Number, "operation" Hex, "background" Skip);
    }
    "sechost.dll" Library {
        "CreateServiceW" Always, false true ("manager" Address, "name" Wide, "display" Wide, "access" Hex, "type" Hex, "start" Number, "errors" Number, "program" Wide, "group" Skip, "tag" Skip, "needs" Skip, "account" Wide, "password" Skip);
        "CreateServiceA" Always, false true ("manager" Address, "name" Ansi, "display" Ansi, "access" Hex, "type" Hex, "start" Number, "errors" Number, "program" Ansi, "group" Skip, "tag" Skip, "needs" Skip, "account" Ansi, "password" Skip);
        "OpenServiceW" Always, false true ("manager" Address, "name" Wide, "access" Hex);
        "StartServiceW" Always, false true ("service" Address, "count" Number, "words" Skip);
        "ControlService" Always, false true ("service" Address, "control" Number, "status" Skip);
        "DeleteService" Always, false true ("service" Address);
        "ChangeServiceConfigW" Always, false true ("service" Address, "type" Hex, "start" Hex, "errors" Hex, "program" Wide, "group" Skip, "tag" Skip, "needs" Skip, "account" Wide, "password" Skip, "display" Wide);
    }
    "combase.dll" Library {
        "CoCreateInstance" Always, false true ("class" Guid, "outer" Skip, "context" Hex, "interface" Guid, "object" Skip);
        "CoCreateInstanceEx" Always, false true ("class" Guid, "outer" Skip, "context" Hex, "server" Skip, "count" Number, "results" Skip);
        "CoGetClassObject" Always, false true ("class" Guid, "context" Hex, "server" Skip, "interface" Guid, "object" Skip);
    }
    "bcrypt.dll" Library {
        "BCryptOpenAlgorithmProvider" Always, false true ("algorithm" Skip, "name" Wide, "provider" Wide, "flags" Hex);
        "BCryptEncrypt" Always, false true ("key" Address, "input" Skip, "size" Number, "padding" Skip, "iv" Skip, "ivSize" Number, "output" Skip, "outputSize" Number, "result" Skip, "flags" Hex);
        "BCryptDecrypt" Always, false true ("key" Address, "input" Skip, "size" Number, "padding" Skip, "iv" Skip, "ivSize" Number, "output" Skip, "outputSize" Number, "result" Skip, "flags" Hex);
    }
    "crypt32.dll" Library {
        "CryptProtectData" Always, false true ("input" Skip, "description" Skip, "entropy" Skip, "reserved" Skip, "prompt" Skip, "flags" Hex, "output" Skip);
        "CryptUnprotectData" Always, false true ("input" Skip, "description" Skip, "entropy" Skip, "reserved" Skip, "prompt" Skip, "flags" Hex, "output" Skip);
    }
    "cryptsp.dll" Library {
        "CryptEncrypt" Always, false true ("key" Address, "hash" Address, "final" Number, "flags" Hex, "data" Skip, "size" Number32, "bufferSize" Number);
        "CryptDecrypt" Always, false true ("key" Address, "hash" Address, "final" Number, "flags" Hex, "data" Skip, "size" Number32);
    }
    "ncrypt.dll" Library {
        "NCryptEncrypt" Always, false true ("key" Address, "input" Skip, "size" Number, "padding" Skip, "output" Skip, "outputSize" Number, "result" Skip, "flags" Hex);
        "NCryptDecrypt" Always, false true ("key" Address, "input" Skip, "size" Number, "padding" Skip, "output" Skip, "outputSize" Number, "result" Skip, "flags" Hex);
        "NCryptSignHash" Always, false true ("key" Address, "padding" Skip, "hash" Skip, "size" Number, "signature" Skip, "signatureSize" Number, "result" Skip, "flags" Hex);
    }
    "ws2_32.dll" Library {
        "GetAddrInfoW" Always, false true ("host" Wide, "service" Wide, "hints" Skip, "result" Addresses);
        "getaddrinfo" Always, false true ("host" Ansi, "service" Ansi, "hints" Skip, "result" Addresses);
        "GetAddrInfoExW" Always, false true ("host" Wide, "service" Wide, "namespace" Number, "provider" Skip, "hints" Skip, "result" Skip, "timeout" Skip, "overlapped" Skip, "routine" Skip, "handle" Skip);
        "gethostbyname" Always, false true ("host" Ansi);
    }
    "dnsapi.dll" Library {
        "DnsQuery_W" Always, false true ("host" Wide, "type" Number, "options" Hex, "extra" Skip, "results" Skip, "reserved" Skip);
    }
    "winhttp.dll" Library {
        "WinHttpConnect" Always, false true ("session" Address, "host" Wide, "port" Number, "reserved" Skip);
        "WinHttpOpenRequest" Always, false true ("connection" Address, "verb" Wide, "path" Wide, "version" Skip, "referrer" Skip, "types" Skip, "flags" Hex);
    }
    "wininet.dll" Library {
        "InternetConnectW" Always, false true ("session" Address, "host" Wide, "port" Number, "user" Skip, "password" Skip, "service" Number, "flags" Hex, "context" Skip);
        "InternetConnectA" Always, false true ("session" Address, "host" Ansi, "port" Number, "user" Skip, "password" Skip, "service" Number, "flags" Hex, "context" Skip);
        "HttpOpenRequestW" Always, false true ("connection" Address, "verb" Wide, "path" Wide, "version" Skip, "referrer" Skip, "types" Skip, "flags" Hex, "context" Skip);
        "HttpOpenRequestA" Always, false true ("connection" Address, "verb" Ansi, "path" Ansi, "version" Skip, "referrer" Skip, "types" Skip, "flags" Hex, "context" Skip);
        "InternetOpenUrlW" Always, false true ("session" Address, "url" Wide, "headers" Skip, "headersLength" Skip, "flags" Hex, "context" Skip);
        "InternetOpenUrlA" Always, false true ("session" Address, "url" Ansi, "headers" Skip, "headersLength" Skip, "flags" Hex, "context" Skip);
    }
};

/// Room for `SPECS`. Checked below.
pub const ROOM: usize = 96;
const _: () = assert!(SPECS_LEN <= ROOM);
const SPECS_LEN: usize = 78;

// ---- records that are not calls

/// A library was loaded: its address, its size and its path.
pub const LOADED: u16 = 0xfff0;
/// Nothing until the end of the ring.
pub const FILLER: u16 = 0xfff1;

// ---- shared memory

/// Differs as soon as the two sides would not understand each other. An app can still have the probe of an older Residue in it.
pub const MAGIC: u32 = magic();
/// To be raised when `Shared` or `Record` change without a change in size.
const LAYOUT: u32 = 1;

const fn magic() -> u32 {
    const fn add(mut sum: u32, bytes: &[u8]) -> u32 {
        let mut index = 0;
        while index < bytes.len() {
            sum = (sum ^ bytes[index] as u32).wrapping_mul(0x0100_0193);
            index += 1;
        }
        // So that the end of one text is not the begin of the next.
        (sum ^ 0xff).wrapping_mul(0x0100_0193)
    }
    let mut sum = add(0x811c_9dc5, &[LAYOUT as u8, (size_of::<Shared>() >> 8) as u8, size_of::<Shared>() as u8, RECORD as u8, (RING >> 20) as u8]);
    let mut spec = 0;
    while spec < SPECS.len() {
        sum = add(add(sum, SPECS[spec].module.as_bytes()), SPECS[spec].name.as_bytes());
        let mut arg = 0;
        while arg < SPECS[spec].args.len() {
            let (name, kind) = SPECS[spec].args[arg];
            sum = add(add(sum, name.as_bytes()), &[kind as u8]);
            arg += 1;
        }
        spec += 1;
    }
    sum
}

/// What `residue_begin` answers.
pub mod answer {
    pub const REFUSED: u32 = 0;
    pub const READY: u32 = 1;
    /// Another Residue listens already.
    pub const BUSY: u32 = 2;
    /// This probe is from another Residue than the one that asks.
    pub const OTHER: u32 = 3;
}
pub const HEADER: usize = 4096;
pub const RING: usize = 8 << 20;
pub const WHOLE: usize = HEADER + RING;
pub const ASKS: usize = 32;
pub const ROOMS: usize = 32;

/// The probe gives up on a Residue that has not been heard from for this long, and lets every call through.
pub const PATIENCE: u64 = 5 * 10_000_000;

pub mod state {
    pub const NOTHING: u32 = 0;
    pub const READY: u32 = 1;
    /// The app does not allow new code. Nothing was changed in it.
    pub const REFUSED: u32 = 2;
}

pub mod hooked {
    /// The library is not loaded.
    pub const NOT_YET: u8 = 0;
    pub const YES: u8 = 1;
    /// Something else changed it first, or it begins with something unusual.
    pub const UNKNOWN_CODE: u8 = 2;
    pub const MISSING: u8 = 3;
}

/// A child that waits, not yet running, until Residue has looked after it. Or the process itself, right before it ends.
#[repr(C)]
pub struct Ask {
    /// 0 is free. Only the probe writes it.
    pub process: AtomicU32,
    /// The process that Residue has looked after. Only Residue writes it, so that no answer is taken for another.
    pub answered: AtomicU32,
}

/// The begin of the shared memory. The ring follows at `HEADER`.
#[repr(C)]
pub struct Shared {
    pub magic: AtomicU32,
    pub state: AtomicU32,
    pub is_on: AtomicU32,
    /// How many of `fix` are used.
    pub fixes: AtomicU32,
    /// The interrupt time of Windows (100 ns), written by Residue all the time.
    pub beat: AtomicU64,
    /// Everything before this was handed out to writers.
    pub head: AtomicU64,
    /// Everything before this was read.
    pub tail: AtomicU64,
    pub lost: AtomicU64,
    /// Address and earlier content of what was changed to load the probe. It puts these back.
    pub fix: [[AtomicU64; 2]; 4],
    /// Memory that the probe has made for itself, so that nobody takes it for the app's.
    pub rooms: [AtomicU64; ROOMS],
    pub asks: [Ask; ASKS],
    pub hooked: [AtomicU8; ROOM],
}

const _: () = assert!(size_of::<Shared>() <= HEADER);

/// Set in `Record::state` when the record is complete. The rest of it is its size.
pub const COMPLETE: u32 = 1 << 31;

/// Followed by the arguments, the addresses of the stack (8 bytes each), and the names. A name has the number of its
/// argument, whether it was cut, its length in bytes, and its bytes.
#[repr(C)]
pub struct Record {
    pub state: AtomicU32,
    pub spec: u16,
    pub args: u8,
    pub frames: u8,
    /// Its own place, so that a damaged one is noticed.
    pub position: u64,
    pub thread: u32,
    pub text: u32,
    pub start: u64,
    pub end: u64,
    pub result: u64,
}

pub const RECORD: usize = size_of::<Record>();
const _: () = assert!(RECORD == 48);

/// The first bytes of a piece of memory that leads the probe to its shared memory. It lies right behind the new list of imports.
pub const SIGN: u64 = 0x5265_7369_6475_6531;

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;

    #[test]
    fn the_table_fits_together() {
        assert_eq!(SPECS.len(), SPECS_LEN);
        for spec in SPECS {
            assert!(spec.args.len() <= MOST_ARGS, "{}", spec.name);
            let highest = match spec.when {
                When::Always => 0,
                When::Other(one) | When::OneOf(one, _) | When::Screen(one) => one,
                When::OtherOrRunnable(one, two) => one.max(two),
            };
            assert!(spec.args.len() > usize::from(highest) || spec.args.is_empty(), "{}", spec.name);
            if spec.args.iter().any(|(_, kind)| *kind == Kind::FileChange) {
                assert_eq!(spec.args.last().unwrap().0, "class");
            }
        }
        let secrets = ["password", "data", "buffer", "words", "iv", "entropy", "headers", "user"];
        for (name, kind) in SPECS.iter().flat_map(|spec| spec.args) {
            assert!(!secrets.contains(name) || *kind == Kind::Skip, "{name} must never be written down");
        }
    }
}
