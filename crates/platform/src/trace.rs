//! A live session with the event system of Windows. Needs administrator rights. It only listens: nothing is put into
//! the watched app, and no driver is installed.

use std::{ffi::c_void, io, mem::offset_of, panic::{AssertUnwindSafe, catch_unwind}, slice, thread::JoinHandle};

use residue_core::events::Source;
use windows::{
    Win32::System::Diagnostics::Etw::*,
    core::{GUID, PCWSTR, PWSTR},
};

use crate::handle::wide;

const PROVIDERS: [(Source, GUID, u64); 7] = [
    // Opening, reading, writing, deleting, renaming and creating.
    (Source::File, GUID::from_u128(0xedd08927_9cc4_4e65_b970_c2560fb5c289), 0x1f80),
    // Closing, setting, deleting and reading values, creating, opening and deleting keys. The data of values is not asked for.
    (Source::Registry, GUID::from_u128(0x70eb4f03_c1de_4f73_a051_33d13d5413bd), 0x7701),
    (Source::Process, GUID::from_u128(0x22fb2cd6_0e7b_422b_a0c7_2fad1fd0e716), 0x10),
    (Source::Network, GUID::from_u128(0x7dd42a49_5329_4832_8dfd_43d979153a88), 0x30),
    (Source::Dns, GUID::from_u128(0x1c95126e_7eea_49a9_a3fe_a378b03ddb4d), 0),
    // Changes of tasks, and questions to the management service.
    (Source::Tasks, GUID::from_u128(0xde7b24ea_73c8_4a09_985d_5bdadcfa9017), 1 << 63),
    (Source::Wmi, GUID::from_u128(0x1418ef04_b0b4_4623_bf7e_d74ab47bbdaa), 1 << 63),
];
const ALREADY_EXISTS: u32 = 183;

/// One event as Windows passes it on.
#[derive(Debug, Clone, Copy)]
pub struct Heard<'a> {
    pub source: Source,
    pub id: u16,
    pub version: u8,
    pub process: u32,
    pub thread: u32,
    /// The same clock as `probe::ticks`.
    pub time: u64,
    pub data: &'a [u8],
}

type Listener = Box<dyn Fn(&Heard) + Send + Sync>;

/// Listens until it is dropped.
pub struct Session {
    name: Vec<u16>,
    reader: PROCESSTRACE_HANDLE,
    thread: Option<JoinHandle<()>>,
    listener: *mut Listener,
}

// SAFETY: the listener is Send + Sync and is only freed in Drop, after the thread that uses it has ended.
unsafe impl Send for Session {}

/// The structure is followed by room for the name of the session.
#[repr(C)]
struct Properties {
    base: EVENT_TRACE_PROPERTIES,
    name: [u16; 128],
}

fn properties() -> Properties {
    let mut properties = Properties { base: EVENT_TRACE_PROPERTIES::default(), name: [0; 128] };
    let base = &mut properties.base;
    base.Wnode.BufferSize = size_of::<Properties>() as u32;
    base.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
    base.Wnode.ClientContext = 1;
    base.LogFileMode = EVENT_TRACE_REAL_TIME_MODE;
    // Every program on the PC writes into these buffers. Too few of them would mean lost events.
    base.BufferSize = 256;
    base.MinimumBuffers = 32;
    base.MaximumBuffers = 128;
    base.FlushTimer = 1;
    base.LoggerNameOffset = offset_of!(Properties, name) as u32;
    properties
}

fn control(name: &[u16], what: EVENT_TRACE_CONTROL) -> Properties {
    let mut properties = properties();
    // SAFETY: the name ends with a zero, and the structure has the size it claims.
    let _ = unsafe { ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), &raw mut properties.base, what) };
    properties
}

fn failed(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code as i32)
}

impl Session {
    /// A session of the same name that was left over from a crash is replaced.
    pub fn start(name: &str, listener: impl Fn(&Heard) + Send + Sync + 'static) -> io::Result<Self> {
        let mut name = wide(name);
        assert!(name.len() <= 128);
        let mut handle = CONTROLTRACE_HANDLE::default();
        let mut begin = || {
            let mut properties = properties();
            // SAFETY: as in `control`.
            unsafe { StartTraceW(&raw mut handle, PCWSTR(name.as_ptr()), &raw mut properties.base) }.0
        };
        let mut code = begin();
        if code == ALREADY_EXISTS {
            control(&name, EVENT_TRACE_CONTROL_STOP);
            code = begin();
        }
        if code != 0 {
            return Err(failed(code));
        }
        for (source, provider, keywords) in PROVIDERS {
            // SAFETY: the session was just started, and the id lives through the call.
            let code = unsafe { EnableTraceEx2(handle, &raw const provider, EVENT_CONTROL_CODE_ENABLE_PROVIDER.0, TRACE_LEVEL_INFORMATION as u8, keywords, 0, 0, None) }.0;
            // These three are a convenience. Everything else is what was asked for.
            if code != 0 && !matches!(source, Source::Dns | Source::Tasks | Source::Wmi) {
                control(&name, EVENT_TRACE_CONTROL_STOP);
                return Err(failed(code));
            }
        }
        let listener: *mut Listener = Box::into_raw(Box::new(Box::new(listener)));
        let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(name.as_mut_ptr()), Context: listener.cast::<c_void>(), ..Default::default() };
        log.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        log.Anonymous2.EventRecordCallback = Some(on_event);
        // SAFETY: the structure and the name live through the call.
        let reader = unsafe { OpenTraceW(&raw mut log) };
        if reader.Value == u64::MAX {
            let error = io::Error::last_os_error();
            control(&name, EVENT_TRACE_CONTROL_STOP);
            // SAFETY: nobody else got the pointer.
            drop(unsafe { Box::from_raw(listener) });
            return Err(error);
        }
        let thread = std::thread::spawn(move || {
            // SAFETY: the handle is open until Drop, which ends this call.
            let _ = unsafe { ProcessTrace(&[reader], None, None) };
        });
        Ok(Self { name, reader, thread: Some(thread), listener })
    }

    /// Events that Windows had to drop because we were too slow.
    pub fn dropped(&self) -> u64 {
        let base = control(&self.name, EVENT_TRACE_CONTROL_QUERY).base;
        u64::from(base.EventsLost) + u64::from(base.RealTimeBuffersLost)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        control(&self.name, EVENT_TRACE_CONTROL_STOP);
        // SAFETY: opened in `start` and closed only here.
        let _ = unsafe { CloseTrace(self.reader) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: the only thread that used it has ended.
        drop(unsafe { Box::from_raw(self.listener) });
    }
}

/// # Safety
/// Called by `ProcessTrace` with a valid record.
unsafe extern "system" fn on_event(record: *mut EVENT_RECORD) {
    // A panic must never reach Windows.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Windows passes a valid record for the duration of the call.
        let Some(record) = (unsafe { record.as_ref() }) else { return };
        let Some((source, ..)) = PROVIDERS.iter().find(|(_, provider, _)| *provider == record.EventHeader.ProviderId) else { return };
        if record.UserData.is_null() {
            return;
        }
        // SAFETY: the record says how long its data is.
        let data = unsafe { slice::from_raw_parts(record.UserData.cast::<u8>(), usize::from(record.UserDataLength)) };
        // SAFETY: the context is our listener, freed only after this thread has ended.
        let listener = unsafe { &*record.UserContext.cast::<Listener>() };
        let header = &record.EventHeader;
        listener(&Heard { source: *source, id: header.EventDescriptor.Id, version: header.EventDescriptor.Version, process: header.ProcessId, thread: header.ThreadId, time: header.TimeStamp as u64, data });
    }));
}
