//! Services: read their settings, remove them and create them again. Always through Windows and never by editing its registry,
//! because it would still have them in memory. Drivers are nobody's business here.

use std::{io, thread, time::{Duration, Instant}};

use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SERVICE_DOES_NOT_EXIST, ERROR_SERVICE_NOT_ACTIVE, WIN32_ERROR},
        Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR},
        System::Services::{
            CloseServiceHandle, ControlService, CreateServiceW, DeleteService, ENUM_SERVICE_TYPE, OpenSCManagerW, OpenServiceW, QUERY_SERVICE_CONFIGW, QueryServiceConfigW, QueryServiceObjectSecurity,
            QueryServiceStatus, SC_HANDLE, SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_ALL_ACCESS, SERVICE_CONTROL_STOP, SERVICE_ERROR, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS,
            SERVICE_START_TYPE, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED, SetServiceObjectSecurity,
        },
    },
    core::{HSTRING, PCWSTR, PWSTR},
};

use crate::handle::wide;

/// Two of the first four kinds are drivers. This leaves only real services.
const IS_DRIVER: u32 = 0x0b;
const DELETE: u32 = 0x1_0000;
const READ_CONTROL: u32 = 0x2_0000;

/// Everything that is needed to create a service again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub title: String,
    pub kind: u32,
    pub start: u32,
    pub on_error: u32,
    pub command: String,
    pub group: String,
    pub needs: Vec<String>,
    pub account: String,
    /// Who may start, stop and change it.
    pub rights: Vec<u8>,
}

impl Settings {
    pub fn is_driver(&self) -> bool {
        self.kind & IS_DRIVER != 0
    }
}

struct Open(SC_HANDLE);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this type and is closed once.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

fn plain(error: windows::core::Error) -> io::Error {
    WIN32_ERROR::from_error(&error).map_or_else(|| error.into(), |code| io::Error::from_raw_os_error(code.0 as i32))
}

fn manager(rights: u32) -> io::Result<Open> {
    // SAFETY: no names means this PC and its only list.
    unsafe { OpenSCManagerW(None, None, rights) }.map(Open).map_err(plain)
}

fn open(name: &str, rights: u32) -> io::Result<Option<Open>> {
    let manager = manager(SC_MANAGER_CONNECT)?;
    // SAFETY: the manager is open and the name outlives the call.
    match unsafe { OpenServiceW(manager.0, &HSTRING::from(name), rights) } {
        Ok(service) => Ok(Some(Open(service))),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
        Err(error) => Err(plain(error)),
    }
}

fn text(start: PWSTR) -> String {
    // SAFETY: Windows ends each of its texts with a zero, inside the buffer that is still there.
    if start.is_null() { String::new() } else { unsafe { start.to_string() }.unwrap_or_default() }
}

/// Texts one after the other, with an empty one at the end.
fn texts(start: PWSTR) -> Vec<String> {
    let (mut found, mut next) = (Vec::new(), start);
    while !next.is_null() {
        let one = text(next);
        if one.is_empty() {
            break;
        }
        // SAFETY: behind the zero of this text begins the next one, or the empty one at the end.
        next = PWSTR(unsafe { next.0.add(one.encode_utf16().count() + 1) });
        found.push(one);
    }
    found
}

/// None if there is no such service.
pub fn settings(name: &str) -> io::Result<Option<Settings>> {
    let Some(service) = open(name, SERVICE_QUERY_CONFIG | READ_CONTROL)? else { return Ok(None) };
    // Eight bytes at a time, so that the buffer is aligned for what Windows puts in.
    let mut buffer = vec![0u64; 1024];
    let mut size = 0;
    // SAFETY: the buffer is aligned and its size is passed along. All texts point into it and are copied while it is there.
    let mut found = unsafe {
        QueryServiceConfigW(service.0, Some(buffer.as_mut_ptr().cast()), (buffer.len() * 8) as u32, &raw mut size).map_err(plain)?;
        let config = &*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>();
        Settings {
            title: text(config.lpDisplayName), kind: config.dwServiceType.0, start: config.dwStartType.0, on_error: config.dwErrorControl.0, command: text(config.lpBinaryPathName),
            group: text(config.lpLoadOrderGroup), needs: texts(config.lpDependencies), account: text(config.lpServiceStartName), rights: vec![],
        }
    };
    let mut rights = vec![0u8; 256];
    loop {
        // SAFETY: the buffer and its size belong together and outlive the call.
        match unsafe { QueryServiceObjectSecurity(service.0, DACL_SECURITY_INFORMATION.0, Some(PSECURITY_DESCRIPTOR(rights.as_mut_ptr().cast())), rights.len() as u32, &raw mut size) } {
            Ok(()) => break,
            Err(error) if error.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() && size as usize > rights.len() => rights.resize(size as usize, 0),
            Err(error) => return Err(plain(error)),
        }
    }
    found.rights = rights;
    Ok(Some(found))
}

/// Stops a service and removes it. Refuses drivers, whoever asks.
pub fn remove(name: &str) -> io::Result<()> {
    if settings(name)?.is_none_or(|settings| settings.is_driver()) {
        return Err(io::Error::other("Not a service"));
    }
    let Some(service) = open(name, DELETE | SERVICE_STOP | SERVICE_QUERY_STATUS)? else { return Ok(()) };
    let mut status = SERVICE_STATUS::default();
    // SAFETY: the service is open and the status outlives both calls.
    unsafe {
        match ControlService(service.0, SERVICE_CONTROL_STOP, &raw mut status) {
            Err(error) if error.code() != ERROR_SERVICE_NOT_ACTIVE.to_hresult() => return Err(plain(error)),
            _ => {}
        }
        let started = Instant::now();
        loop {
            QueryServiceStatus(service.0, &raw mut status).map_err(plain)?;
            if status.dwCurrentState == SERVICE_STOPPED {
                break;
            }
            if started.elapsed() > Duration::from_secs(15) {
                return Err(io::Error::other("It does not stop"));
            }
            thread::sleep(Duration::from_millis(100));
        }
        DeleteService(service.0).map_err(plain)
    }
}

/// Creates a service as it was. It is not started. Fails if there is one with this name.
pub fn create(name: &str, settings: &Settings) -> io::Result<()> {
    if settings.is_driver() {
        return Err(io::Error::other("Not a service"));
    }
    let manager = manager(SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE)?;
    let optional = |text: &str| (!text.is_empty()).then(|| wide(text));
    let start = |text: &Option<Vec<u16>>| text.as_ref().map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
    let (group, account) = (optional(&settings.group), optional(&settings.account));
    let needs = (!settings.needs.is_empty()).then(|| settings.needs.iter().flat_map(|name| wide(name)).chain([0]).collect::<Vec<u16>>());
    // SAFETY: all texts live until the end of this function and end with a zero, the list with two.
    unsafe {
        let service = Open(CreateServiceW(
            manager.0, &HSTRING::from(name), &HSTRING::from(&settings.title), SERVICE_ALL_ACCESS, ENUM_SERVICE_TYPE(settings.kind), SERVICE_START_TYPE(settings.start), SERVICE_ERROR(settings.on_error),
            &HSTRING::from(&settings.command), start(&group), None, start(&needs), start(&account), None,
        ).map_err(plain)?);
        if settings.rights.is_empty() {
            return Ok(());
        }
        let mut rights = settings.rights.clone();
        SetServiceObjectSecurity(service.0, DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR(rights.as_mut_ptr().cast())).map_err(plain)
    }
}
