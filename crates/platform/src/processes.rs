//! What is running, and the names Windows itself uses for drives and people.

use std::{collections::HashMap, io};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree},
        Security::{Authorization::ConvertSidToStringSidW, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser},
        Storage::FileSystem::{GetLogicalDrives, QueryDosDeviceW},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Threading::{GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
    },
    core::{HSTRING, PWSTR},
};

use crate::handle::{Owned, from_wide};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    pub parent: u32,
    /// "chrome.exe"
    pub name: String,
    /// None for programs of Windows that this account may not look at.
    pub path: Option<String>,
}

pub fn all() -> io::Result<Vec<Process>> {
    some(|_| true)
}

/// Only those with one of these names. Much cheaper, because the others are not looked at.
pub fn named(names: &[String]) -> io::Result<Vec<Process>> {
    some(|name| names.iter().any(|wanted| wanted.eq_ignore_ascii_case(name)))
}

fn some(is_wanted: impl Fn(&str) -> bool) -> io::Result<Vec<Process>> {
    // SAFETY: the snapshot is owned and closed, and the entry says how large it is.
    unsafe {
        let snapshot = Owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = Vec::new();
        let mut more = Process32FirstW(snapshot.0, &raw mut entry).is_ok();
        while more {
            let name = from_wide(&entry.szExeFile);
            if is_wanted(&name) {
                found.push(Process { id: entry.th32ProcessID, parent: entry.th32ParentProcessID, name, path: path_of(entry.th32ProcessID) });
            }
            more = Process32NextW(snapshot.0, &raw mut entry).is_ok();
        }
        Ok(found)
    }
}

pub fn path_of(id: u32) -> Option<String> {
    if id == 0 {
        return None;
    }
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: only the right to read the name is asked for, and the buffer knows its length.
    unsafe {
        let process = Owned(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &raw mut length).ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// The children of a process, quickly.
pub fn children(of: u32) -> io::Result<Vec<Process>> {
    // SAFETY: as in `all`.
    unsafe {
        let snapshot = Owned(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?);
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = Vec::new();
        let mut more = Process32FirstW(snapshot.0, &raw mut entry).is_ok();
        while more {
            if entry.th32ParentProcessID == of {
                found.push(Process { id: entry.th32ProcessID, parent: of, name: from_wide(&entry.szExeFile), path: None });
            }
            more = Process32NextW(snapshot.0, &raw mut entry).is_ok();
        }
        Ok(found)
    }
}

/// While this is held, Windows does not give the number to another process.
pub struct Held(Owned);

impl Held {
    pub fn open(id: u32) -> Option<Self> {
        // SAFETY: only asks for the right to read the exit code.
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) }.ok().map(|process| Self(Owned(process)))
    }

    /// The code it ended with, once it has.
    pub fn exit(&self) -> Option<u32> {
        // Windows answers this while a process runs. Nobody should end with it.
        const RUNS: u32 = 259;
        let mut code = 0;
        // SAFETY: our own handle.
        unsafe { GetExitCodeProcess(self.0.0, &raw mut code).is_ok() && code != RUNS }.then_some(code)
    }
}

/// A process and everything it has started.
pub fn family(of: &[u32], all: &[Process]) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    all.iter().for_each(|process| children.entry(process.parent).or_default().push(process.id));
    let (mut found, mut next) = (Vec::new(), of.to_vec());
    while let Some(id) = next.pop() {
        if id != 0 && !found.contains(&id) {
            found.push(id);
            next.extend(children.get(&id).into_iter().flatten());
        }
    }
    found
}

/// `\Device\HarddiskVolume3` and `C:`, for every drive.
pub fn drives() -> Vec<(String, String)> {
    // SAFETY: takes nothing and returns one bit for every letter.
    let letters = unsafe { GetLogicalDrives() };
    (0..26).filter(|bit| letters & (1 << bit) != 0).filter_map(|bit| {
        let drive = format!("{}:", char::from(b'A' + bit));
        let mut buffer = [0u16; 512];
        // SAFETY: the name outlives the call, and the buffer knows its length.
        let length = unsafe { QueryDosDeviceW(&HSTRING::from(drive.as_str()), Some(&mut buffer)) };
        (length > 0).then(|| (from_wide(&buffer), drive))
    }).collect()
}

/// The security id of the person who runs this program, such as `S-1-5-21-…`.
pub fn person() -> Option<String> {
    let mut token = HANDLE::default();
    let mut buffer = [0u64; 32];
    let mut size = 0;
    let mut text = PWSTR::null();
    // SAFETY: the buffer is aligned and its size is passed along. The text is copied before it is freed.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).ok()?;
        let answer = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), size_of_val(&buffer) as u32, &raw mut size);
        let _ = CloseHandle(token);
        answer.ok()?;
        ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &raw mut text).ok()?;
        let person = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.as_ptr().cast())));
        person
    }
}
