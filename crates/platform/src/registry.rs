//! Lists registry keys and fingerprints their values. Opens everything for reading only.

use std::{io, sync::Mutex};

use residue_core::snapshot::{Key, Value};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS, WIN32_ERROR},
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_OPTION_OPEN_LINK, REG_SAM_FLAGS, REG_VALUE_TYPE, RegCloseKey, RegCreateKeyExW,
            RegDeleteKeyExW, RegDeleteValueW, RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
        },
    },
    core::{HSTRING, PWSTR},
};

#[derive(Debug, Clone)]
pub struct Root {
    /// Starts with HKLM or HKCU.
    pub path: String,
}

/// Where installers register programs, services, tasks, file types and settings.
pub fn usual_roots() -> Vec<Root> {
    [
        r"HKLM\SOFTWARE",
        r"HKLM\SYSTEM\CurrentControlSet\Services",
        r"HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
        r"HKCU\Software",
        r"HKCU\Environment",
    ]
    .map(|path| Root { path: path.to_owned() })
    .to_vec()
}

/// FNV-1a. Recordings stay on disk, so this must give the same answer in every version of the app.
pub fn fingerprint(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

/// Settings are small. Larger values are usually caches.
const MOST_DATA: usize = 2048;
const LONGEST_KEY: usize = 256;
const LONGEST_NAME: usize = 16_384;

struct Open(HKEY);

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by this type and is closed once.
        let _ = unsafe { RegCloseKey(self.0) };
    }
}

fn split(path: &str) -> Result<(HKEY, HSTRING), WIN32_ERROR> {
    let (root, below) = path.split_once('\\').unwrap_or((path, ""));
    match root {
        "HKLM" => Ok((HKEY_LOCAL_MACHINE, HSTRING::from(below))),
        "HKCU" => Ok((HKEY_CURRENT_USER, HSTRING::from(below))),
        _ => Err(ERROR_FILE_NOT_FOUND),
    }
}

fn open(path: &str) -> Result<Open, WIN32_ERROR> {
    open_for(path, KEY_READ)
}

fn open_for(path: &str, rights: REG_SAM_FLAGS) -> Result<Open, WIN32_ERROR> {
    let (root, below) = split(path)?;
    let mut key = HKEY::default();
    // Links lead to what is found elsewhere anyway, sometimes in a circle. Only this one leads to a place of its own.
    let options = if path.eq_ignore_ascii_case(r"HKCU\Software\Classes") { 0 } else { REG_OPTION_OPEN_LINK.0 };
    // SAFETY: the name outlives the call, and the handle is owned by the result.
    let status = unsafe { RegOpenKeyExW(root, &below, Some(options), rights | KEY_WOW64_64KEY, &raw mut key) };
    if status == ERROR_SUCCESS { Ok(Open(key)) } else { Err(status) }
}

/// Returns the keys and the places that could not be read.
pub fn read(roots: &[Root], with_data: bool) -> (Vec<Key>, Vec<String>) {
    let keys = Mutex::new(Vec::new());
    let unreadable = Mutex::new(Vec::new());
    rayon::scope(|scope| {
        for root in roots {
            let (keys, unreadable) = (&keys, &unreadable);
            scope.spawn(move |scope| visit(scope, root.path.clone(), with_data, keys, unreadable));
        }
    });
    (keys.into_inner().unwrap_or_default(), unreadable.into_inner().unwrap_or_default())
}

fn visit<'a>(scope: &rayon::Scope<'a>, path: String, with_data: bool, keys: &'a Mutex<Vec<Key>>, unreadable: &'a Mutex<Vec<String>>) {
    let key = match open(&path) {
        Ok(key) => key,
        Err(ERROR_FILE_NOT_FOUND) => return,
        Err(_) => return unreadable.lock().unwrap().push(path),
    };
    for name in children(&key) {
        let below = format!("{path}\\{name}");
        scope.spawn(move |scope| visit(scope, below, with_data, keys, unreadable));
    }
    let values = values(&key, with_data);
    crate::PROGRESS.fetch_add(values.len(), std::sync::atomic::Ordering::Relaxed);
    keys.lock().unwrap().push(Key { path, values });
}

fn children(key: &Open) -> Vec<String> {
    let mut found = Vec::new();
    let mut name = [0u16; LONGEST_KEY];
    for index in 0.. {
        let mut length = name.len() as u32;
        // SAFETY: the buffer and its length belong together and outlive the call.
        let status = unsafe { RegEnumKeyExW(key.0, index, Some(PWSTR(name.as_mut_ptr())), &raw mut length, None, None, None, None) };
        if status != ERROR_SUCCESS {
            break;
        }
        found.push(String::from_utf16_lossy(&name[..length as usize]));
    }
    found
}

fn values(key: &Open, with_data: bool) -> Vec<Value> {
    let mut found = Vec::new();
    let mut name = vec![0u16; LONGEST_NAME];
    let mut data = vec![0u8; 4096];
    let mut index = 0;
    loop {
        let (mut name_length, mut size, mut kind) = (name.len() as u32, data.len() as u32, 0u32);
        // SAFETY: both buffers and their lengths belong together and outlive the call.
        let status = unsafe {
            RegEnumValueW(key.0, index, Some(PWSTR(name.as_mut_ptr())), &raw mut name_length, None, Some(&raw mut kind), Some(data.as_mut_ptr()), Some(&raw mut size))
        };
        match status {
            ERROR_SUCCESS => {
                found.push(Value { name: String::from_utf16_lossy(&name[..name_length as usize]), kind, fingerprint: fingerprint(&data[..size as usize]), data: (with_data && size as usize <= MOST_DATA).then(|| data[..size as usize].to_vec()) });
                index += 1;
            }
            // Try the same value again with enough room.
            ERROR_MORE_DATA if (size as usize) > data.len() => data.resize(size as usize, 0),
            _ => return found,
        }
    }
}

/// One value with its exact bytes. Read only for what is about to be removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Data {
    pub kind: u32,
    pub bytes: Vec<u8>,
}

fn done(status: WIN32_ERROR) -> io::Result<()> {
    if status == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(status.0 as i32)) }
}

fn failed(status: WIN32_ERROR) -> io::Error {
    io::Error::from_raw_os_error(status.0 as i32)
}

/// Returns None when the key does not exist.
pub fn look(path: &str) -> io::Result<Option<(Vec<Value>, Vec<String>)>> {
    match open(path) {
        Ok(key) => Ok(Some((values(&key, false), children(&key)))),
        Err(ERROR_FILE_NOT_FOUND) => Ok(None),
        Err(status) => Err(failed(status)),
    }
}

pub fn get(path: &str, name: &str) -> io::Result<Option<Data>> {
    let key = match open(path) {
        Ok(key) => key,
        Err(ERROR_FILE_NOT_FOUND) => return Ok(None),
        Err(status) => return Err(failed(status)),
    };
    let name = HSTRING::from(name);
    let mut bytes = Vec::new();
    loop {
        let (mut kind, mut size) = (REG_VALUE_TYPE::default(), bytes.len() as u32);
        let buffer = if bytes.is_empty() { None } else { Some(bytes.as_mut_ptr()) };
        // SAFETY: the buffer and its size belong together and outlive the call.
        let status = unsafe { RegQueryValueExW(key.0, &name, None, Some(&raw mut kind), buffer, Some(&raw mut size)) };
        match status {
            // An exact buffer matters: with room to spare, Windows repairs text that has no end, and the copy would not be exact.
            ERROR_SUCCESS if size as usize == bytes.len() => return Ok(Some(Data { kind: kind.0, bytes })),
            ERROR_SUCCESS | ERROR_MORE_DATA => bytes.resize(size as usize, 0),
            ERROR_FILE_NOT_FOUND => return Ok(None),
            status => return Err(failed(status)),
        }
    }
}

/// Creates the key if it is not there. Used by undo only.
pub fn put(path: &str, name: &str, data: &Data) -> io::Result<()> {
    let key = create(path)?;
    // SAFETY: the name and the bytes outlive the call.
    done(unsafe { RegSetValueExW(key.0, &HSTRING::from(name), None, REG_VALUE_TYPE(data.kind), Some(&data.bytes)) })
}

pub fn put_key(path: &str) -> io::Result<()> {
    create(path).map(drop)
}

fn create(path: &str) -> io::Result<Open> {
    let (root, below) = split(path).map_err(failed)?;
    let mut key = HKEY::default();
    // SAFETY: the name outlives the call, and the handle is owned by the result.
    let status = unsafe { RegCreateKeyExW(root, &below, None, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY, None, &raw mut key, None) };
    if status == ERROR_SUCCESS { Ok(Open(key)) } else { Err(failed(status)) }
}

pub fn remove_value(path: &str, name: &str) -> io::Result<()> {
    let key = open_for(path, KEY_READ | KEY_WRITE).map_err(failed)?;
    // SAFETY: the name outlives the call.
    done(unsafe { RegDeleteValueW(key.0, &HSTRING::from(name)) })
}

/// Removes a key only if it is empty. Windows itself refuses keys with other keys below, and values are checked here.
pub fn remove_empty_key(path: &str) -> io::Result<()> {
    if look(path)?.is_some_and(|(values, children)| !values.is_empty() || !children.is_empty()) {
        return Err(io::Error::new(io::ErrorKind::DirectoryNotEmpty, "The key is not empty"));
    }
    let (root, below) = split(path).map_err(failed)?;
    // SAFETY: the name outlives the call.
    done(unsafe { RegDeleteKeyExW(root, &below, KEY_WOW64_64KEY.0, None) })
}

pub fn from_units(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|unit| *unit != 0).collect();
    String::from_utf16_lossy(&units)
}

/// A value as text, exactly as it is written.
pub fn raw_text(path: &str, name: &str) -> Option<String> {
    let data = get(path, name).ok()??;
    matches!(data.kind, 1 | 2).then(|| from_units(&data.bytes))
}

/// A value as text, if it is one. Variables such as %ProgramFiles% are filled in.
pub fn text(path: &str, name: &str) -> Option<String> {
    let data = get(path, name).ok()??;
    match data.kind {
        1 => Some(from_units(&data.bytes)),
        2 => Some(fill_in(&from_units(&data.bytes))),
        _ => None,
    }
    .map(|text| text.trim().to_owned())
    .filter(|text| !text.is_empty())
}

pub fn number(path: &str, name: &str) -> Option<u32> {
    let data = get(path, name).ok()??;
    (data.kind == 4).then(|| data.bytes.first_chunk().map(|bytes| u32::from_le_bytes(*bytes)))?
}

/// Any value for people, the way Sigma writes it: "DWORD (0x00000001)". Long ones are cut.
pub fn shown(path: &str, name: &str) -> Option<String> {
    const MOST: usize = 4096;
    let data = get(path, name).ok()??;
    let bytes = &data.bytes[..data.bytes.len().min(MOST)];
    Some(match data.kind {
        1 | 2 => from_units(bytes),
        4 => format!("DWORD (0x{:08x})", u32::from_le_bytes(*bytes.first_chunk()?)),
        7 => {
            let units: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
            String::from_utf16_lossy(&units).trim_matches('\0').replace('\0', ", ")
        }
        11 => { let value = u64::from_le_bytes(*bytes.first_chunk()?); format!("QWORD (0x{:08x}-0x{:08x})", value >> 32, value as u32) }
        _ => "Binary Data".to_owned(),
    })
}

pub fn text_data(text: &str) -> Data {
    Data { kind: 1, bytes: text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }
}

pub fn fill_in(text: &str) -> String {
    let mut result = text.to_owned();
    if !text.contains('%') {
        return result;
    }
    for (name, value) in std::env::vars() {
        let wanted = format!("%{}%", name.to_lowercase());
        while let Some(at) = result.to_lowercase().find(&wanted) {
            // Lower case can change the length of rare letters. Then the text is better left alone.
            if !result.is_char_boundary(at) || result.get(at..at + wanted.len()).is_none() || value.to_lowercase().contains(&wanted) {
                break;
            }
            result.replace_range(at..at + wanted.len(), &value);
        }
    }
    result
}
