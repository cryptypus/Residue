//! What an uninstaller would remove, read without running it. Only hints: an uninstaller can be old, wrong or hostile.

use std::{fs::{self, File}, io::Read, path::Path};

use serde::Serialize;

use crate::{Fact, bytes_named, kind::Family};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Named {
    /// True if it comes from a list that the installer has kept, and not from text in a program.
    pub is_list: bool,
    /// Files and folders.
    pub paths: Vec<String>,
    /// `HKLM\SOFTWARE\Fern`
    pub keys: Vec<String>,
    /// A key and the name of a value in it.
    pub values: Vec<(String, String)>,
    pub services: Vec<String>,
    /// Names of driver files, such as `fern.sys`.
    pub drivers: Vec<String>,
}

const MOST: u64 = 64 * 1024 * 1024;

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The texts of one entry. Each begins with its length.
fn texts(data: &[u8]) -> Vec<String> {
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(first) = data.get(at) {
        let (start, length, is_wide) = match first {
            0xff => break,
            0xfe => match number(data, at + 1).map(u32::cast_signed) {
                Some(length) => (at + 5, length.unsigned_abs() as usize, length < 0),
                None => break,
            },
            0xfd => match data.get(at + 1..at + 3) {
                Some(length) => (at + 3, usize::from(u16::from_le_bytes([length[0], length[1]])), false),
                None => break,
            },
            length => (at + 1, usize::from(*length), false),
        };
        let Some(text) = start.checked_add(length).and_then(|end| data.get(start..end)) else { break };
        found.push(if is_wide { String::from_utf16_lossy(&text.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>()) } else { String::from_utf8_lossy(text).into_owned() });
        at = start + length;
    }
    found
}

/// Inno Setup keeps a list of everything it has installed next to its uninstaller, as `unins000.dat`.
fn inno(bytes: &[u8]) -> Option<Named> {
    const HEAD: usize = 448;
    if !bytes.starts_with(b"Inno Setup Uninstall Log (b)") {
        return None;
    }
    // Blocks of up to 4 KB. Each says its size twice, the second time upside down.
    let (mut entries, mut at) = (Vec::with_capacity(bytes.len()), HEAD);
    while let (Some(size), Some(turned)) = (number(bytes, at), number(bytes, at + 4)) {
        if size != !turned {
            break;
        }
        let Some(block) = bytes.get(at + 12..at + 12 + size as usize) else { break };
        entries.extend_from_slice(block);
        at += 12 + size as usize;
    }
    let (mut named, mut at) = (Named { is_list: true, ..Named::default() }, 0);
    for _ in 0..number(bytes, 324)? {
        let Some(head) = entries.get(at..at + 10) else { break };
        let (kind, extra, size) = (u16::from_le_bytes([head[0], head[1]]), number(head, 2)?, number(head, 6)? as usize);
        let Some(data) = (at + 10).checked_add(size).and_then(|end| entries.get(at + 10..end)) else { break };
        at += 10 + size;
        match kind {
            0x81 | 0x82 => named.paths.extend(texts(data).into_iter().next()),
            0x86 | 0x87 | 0x89 => {
                let mut texts = texts(data).into_iter();
                let Some(key) = texts.next().and_then(|key| full(extra & 0x80ff_ffff, extra & 0x0100_0000 != 0, &key)) else { continue };
                if kind == 0x86 { named.keys.push(key) } else { named.values.push((key, texts.next().unwrap_or_default())) }
            }
            _ => {}
        }
    }
    Some(named)
}

/// Older programs see a registry of their own. Windows keeps it in one more key.
fn full(root: u32, is_64_bit: bool, key: &str) -> Option<String> {
    let key = key.trim_matches('\\');
    match root {
        0x8000_0000 => Some(format!(r"HKLM\SOFTWARE\Classes\{key}")),
        0x8000_0001 => Some(format!(r"HKCU\{key}")),
        0x8000_0002 => Some(match key.get(..9) {
            Some(start) if !is_64_bit && start.eq_ignore_ascii_case(r"software\") => format!(r"HKLM\SOFTWARE\WOW6432Node\{}", &key[9..]),
            _ => format!(r"HKLM\{key}"),
        }),
        _ => None,
    }
}

/// A line such as `HKLM\Software\Fern  [Path]` from the tables of a package.
fn package(installs: &[Fact]) -> Named {
    let mut named = Named { is_list: true, ..Named::default() };
    // Anything in square brackets is filled in later, by the installer.
    for Fact { name, value } in installs {
        match name.as_str() {
            "Service" => named.services.push(value.rsplit_once(" (").and_then(|(_, name)| name.strip_suffix(')')).unwrap_or(value).to_owned()),
            "Registry" => {
                let (key, name) = value.split_once("  [").map_or((value.as_str(), None), |(key, name)| (key, name.strip_suffix(']')));
                let key = key.strip_prefix("HKCR\\").map_or(key.to_owned(), |key| format!(r"HKLM\SOFTWARE\Classes\{key}"));
                match name {
                    _ if key.contains('[') || !key.starts_with("HK") => {}
                    Some(name) if !name.contains('[') && !["+", "-", "*"].contains(&name) => named.values.push((key, name.to_owned())),
                    _ => named.keys.push(key),
                }
            }
            _ => {}
        }
    }
    named.services.retain(|name| !name.contains('['));
    named
}

/// `file` is the uninstaller or the package that Windows has kept. None if it cannot be read.
pub fn look(file: &Path) -> Option<Named> {
    let log = file.with_extension("dat");
    if fs::metadata(&log).is_ok_and(|details| details.len() <= MOST)
        && let Some(named) = fs::read(&log).ok().and_then(|bytes| inno(&bytes))
    {
        return Some(named);
    }
    let mut bytes = Vec::new();
    File::open(file).ok()?.take(MOST).read_to_end(&mut bytes).ok()?;
    let report = bytes_named(&bytes, &file.file_name()?.to_string_lossy());
    if report.family == Family::Installer {
        return Some(package(&report.installs));
    }
    let drivers = report.mentions.paths.iter().filter_map(|path| path.rsplit('\\').next()).filter(|name| name.to_lowercase().ends_with(".sys")).map(str::to_owned).collect();
    Some(Named { keys: report.mentions.keys, paths: report.mentions.paths, drivers, ..Named::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        let units: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        [vec![0xfe], (-(units.len() as i32)).to_le_bytes().to_vec(), units].concat()
    }

    fn log(entries: &[(u16, u32, Vec<Vec<u8>>)]) -> Vec<u8> {
        let mut bytes = b"Inno Setup Uninstall Log (b) 64-bit".to_vec();
        bytes.resize(448, 0);
        bytes[324..328].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        let all: Vec<u8> = entries.iter().flat_map(|(kind, extra, texts)| {
            let data = [texts.concat(), vec![0xff]].concat();
            [kind.to_le_bytes().to_vec(), extra.to_le_bytes().to_vec(), (data.len() as u32).to_le_bytes().to_vec(), data].concat()
        }).collect();
        // Small blocks, so that entries are torn apart like in a real one.
        for block in all.chunks(50) {
            let size = block.len() as u32;
            bytes.extend([size.to_le_bytes(), (!size).to_le_bytes(), [0; 4]].concat());
            bytes.extend(block);
        }
        bytes
    }

    #[test]
    fn a_list_of_inno_setup_is_read_and_a_damaged_one_does_no_harm() {
        let bytes = log(&[
            (0x10, 0, vec![]), (0x20, 0, vec![vec![0; 90]]),
            (0x82, 0, vec![wide(r"C:\Program Files\Fern\fern.exe")]), (0x81, 0, vec![wide(r"C:\ProgramData\Färn")]),
            (0x86, 0x8100_0002, vec![wide(r"Software\Fern")]), (0x86, 0x8000_0002, vec![wide(r"Software\Fern")]), (0x89, 0x8100_0001, vec![wide(r"Software\Run"), wide("Fern")]),
            (0x88, 0x8100_0001, vec![wide(r"Software\Fern Makers")]), (0x86, 0x8100_0000, vec![b"\x05.fern".to_vec()]),
        ]);
        let named = inno(&bytes).unwrap();
        assert_eq!(named.paths, [r"C:\Program Files\Fern\fern.exe", r"C:\ProgramData\Färn"]);
        assert_eq!(named.keys, [r"HKLM\Software\Fern", r"HKLM\SOFTWARE\WOW6432Node\Fern", r"HKLM\SOFTWARE\Classes\.fern"], "a key that goes only if it is empty belongs to others too");
        assert_eq!(named.values, [(r"HKCU\Software\Run".to_owned(), "Fern".to_owned())]);
        for end in 0..bytes.len() {
            let _ = inno(&bytes[..end]);
            let mut other = bytes.clone();
            other[end] ^= 0xff;
            let _ = inno(&other);
        }
    }

    #[test]
    fn packages_name_keys_values_and_services() {
        let fact = |name: &str, value: &str| Fact { name: name.into(), value: value.into() };
        let named = package(&[fact("Service", "Fern Update (FernUpdate)"), fact("Service", "Plain"), fact("Registry", r"HKLM\Software\Fern"), fact("Registry", r"HKCR\.fern  [Type]"), fact("Registry", r"HKLM\Software\[Name]"), fact("Registry", r"HKCU\Software\Fern  [+]")]);
        assert_eq!(named.services, ["FernUpdate", "Plain"]);
        assert_eq!(named.keys, [r"HKLM\Software\Fern", r"HKCU\Software\Fern"]);
        assert_eq!(named.values, [(r"HKLM\SOFTWARE\Classes\.fern".to_owned(), "Type".to_owned())]);
    }
}
