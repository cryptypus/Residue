//! Pieces of the memory of a watched app. Their names say what they are: "app.exe 1234 0x7ff61000.mapped" is a program
//! the way it lay in memory, and ".code64" or ".code32" is code without any structure around it.

use std::borrow::Cow;

use memchr::memmem;
use serde::{Deserialize, Serialize};

const PAGE: usize = 4096;
const MOST: usize = 64;
/// Larger ones are damaged headers.
const LARGEST: usize = 256 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Mapped,
    Code { is_64: bool },
}

/// What the name of a file says, and the address it lay at.
pub fn piece(name: &str) -> Option<(Piece, u64)> {
    let (before, ending) = name.rsplit_once('.')?;
    let piece = match ending {
        "mapped" => Piece::Mapped,
        "code64" => Piece::Code { is_64: true },
        "code32" => Piece::Code { is_64: false },
        _ => return None,
    };
    Some((piece, u64::from_str_radix(before.rsplit_once("0x")?.1, 16).ok()?))
}

/// A program somewhere in a longer piece of memory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inlay {
    pub at: usize,
    pub size: usize,
    /// Laid out to run, and not like the file.
    pub is_mapped: bool,
}

fn half(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..)?.first_chunk().map(|two| usize::from(u16::from_le_bytes(*two)))
}

fn word(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..)?.first_chunk().map(|four| u32::from_le_bytes(*four) as usize)
}

/// Places in the header of a program.
struct Header {
    /// Of "PE".
    at: usize,
    is_64: bool,
    size: usize,
    /// The size of all headers together.
    headers: usize,
    sections: usize,
    count: usize,
}

impl Header {
    fn read(bytes: &[u8]) -> Option<Self> {
        if !bytes.starts_with(b"MZ") {
            return None;
        }
        let at = word(bytes, 0x3c).filter(|at| (4..PAGE).contains(at))?;
        if bytes.get(at..at + 4)? != b"PE\0\0" || ![0x14c, 0x8664, 0xaa64].contains(&half(bytes, at + 4)?) {
            return None;
        }
        let is_64 = match half(bytes, at + 24)? { 0x10b => false, 0x20b => true, _ => return None };
        let header = Self { at, is_64, size: word(bytes, at + 80)?, headers: word(bytes, at + 84)?, sections: at + 24 + half(bytes, at + 20)?, count: half(bytes, at + 6)? };
        ((1..=96).contains(&header.count) && (PAGE..=LARGEST).contains(&header.size) && header.headers <= header.size && header.sections + header.count * 40 <= bytes.len()).then_some(header)
    }

    /// Size and address in memory, size and place in the file.
    fn section(&self, bytes: &[u8], index: usize) -> Option<[usize; 4]> {
        let at = self.sections + index * 40;
        Some([word(bytes, at + 8)?, word(bytes, at + 12)?, word(bytes, at + 16)?, word(bytes, at + 20)?])
    }
}

fn is_empty(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0)
}

/// Whether a table that every compiler writes the same way begins here.
fn is_table(bytes: &[u8], table: usize, at: usize, size: usize) -> bool {
    const RESOURCES: usize = 2;
    const FUNCTIONS: usize = 3;
    const MOVES: usize = 5;
    let (Some(first), Some(second), Some(third), Some(fourth)) = (word(bytes, at), word(bytes, at + 4), word(bytes, at + 8), word(bytes, at + 12)) else { return false };
    match table {
        RESOURCES => first == 0 && (1..=64).contains(&((fourth & 0xffff) + (fourth >> 16))) && word(bytes, at + 20).is_some_and(|entry| entry & 0x7fff_ffff < size),
        FUNCTIONS => 0 < first && first < second && second < size && 0 < third && third < size && second <= fourth,
        MOVES => first != 0 && first.is_multiple_of(PAGE) && first < size && (8..=8 + PAGE * 2).contains(&second) && second.is_multiple_of(4),
        _ => false,
    }
}

/// Files whose sections begin at the same place in both layouts are told apart by a table that lies elsewhere.
fn by_tables(bytes: &[u8], header: &Header, sections: &[[usize; 4]]) -> Option<bool> {
    let tables = header.at + 24 + if header.is_64 { 112 } else { 96 };
    [5, 3, 2].into_iter().find_map(|table| {
        let address = word(bytes, tables + table * 8).filter(|address| *address != 0)?;
        let [_, start, _, place] = *sections.iter().find(|[size, start, stored, _]| (*start..start + size.max(stored)).contains(&address))?;
        if start == place {
            return None;
        }
        match (is_table(bytes, table, address, header.size), is_table(bytes, table, address - start + place, header.size)) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        }
    })
}

fn inlay(bytes: &[u8]) -> Option<(usize, bool)> {
    let header = Header::read(bytes)?;
    let sections: Vec<[usize; 4]> = (0..header.count).filter_map(|index| header.section(bytes, index)).collect();
    let of_file = sections.iter().map(|[.., size, place]| place.saturating_add(*size)).max()?;
    // Between the headers and the first section there is nothing in memory, and the first section in a file.
    let [_, first, _, place] = *sections.iter().filter(|[.., size, _]| *size > 0).min_by_key(|[_, address, ..]| *address)?;
    let has = |at: usize| bytes.get(at..at + 64).is_some_and(|begin| !is_empty(begin));
    let is_mapped = by_tables(bytes, &header, &sections).unwrap_or_else(|| place == first || has(first) && bytes.get(header.headers.max(place)..first).is_none_or(is_empty));
    let size = if is_mapped { header.size } else { of_file };
    // Often only the beginning of a file was read, and nothing follows.
    let stored: Vec<_> = sections.iter().filter(|[.., size, _]| *size > 0).collect();
    let is_there = |[_, address, stored, place]: &[usize; 4]| {
        let start = if is_mapped { *address } else { *place };
        bytes.get(start..start + (*stored).min(PAGE)).is_some_and(|begin| !is_empty(begin))
    };
    let there = stored.iter().filter(|section| is_there(section)).count();
    ((PAGE / 4..=LARGEST).contains(&size) && size <= bytes.len() && there * 3 >= stored.len() * 2).then_some((size, is_mapped))
}

/// Programs that begin anywhere in it.
pub fn programs(bytes: &[u8]) -> Vec<Inlay> {
    let mut found: Vec<Inlay> = Vec::new();
    let mut end = 0;
    for at in memmem::find_iter(bytes, b"MZ") {
        if at < end {
            continue;
        }
        if let Some((size, is_mapped)) = inlay(&bytes[at..]) {
            found.push(Inlay { at, size, is_mapped });
            end = at + size;
            if found.len() == MOST {
                break;
            }
        }
    }
    found
}

/// A program from memory, with a header that says where everything lies now. Everything else stays as it is.
pub fn readable<'a>(bytes: &'a [u8], name: &str) -> Cow<'a, [u8]> {
    match piece(name) {
        Some((Piece::Mapped, base)) => rebuilt(bytes, base).map_or(Cow::Borrowed(bytes), Cow::Owned),
        _ => Cow::Borrowed(bytes),
    }
}

fn rebuilt(bytes: &[u8], base: u64) -> Option<Vec<u8>> {
    let header = Header::read(bytes)?;
    let mut made = bytes.to_vec();
    let mut put = |at: usize, value: &[u8]| if let Some(place) = made.get_mut(at..at + value.len()) { place.copy_from_slice(value) };
    let number = |value: usize| u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes();
    if header.is_64 { put(header.at + 48, &base.to_le_bytes()) } else { put(header.at + 52, &number(base as usize)) }
    // The certificates are not in memory.
    put(header.at + 24 + if header.is_64 { 112 } else { 96 } + 4 * 8, &[0; 8]);
    let mut starts: Vec<usize> = (0..header.count).filter_map(|index| header.section(bytes, index)).map(|[_, address, ..]| address).collect();
    starts.sort_unstable();
    for index in 0..header.count {
        let [size, address, stored, _] = header.section(bytes, index)?;
        // Up to the next one.
        let end = starts.iter().copied().find(|start| *start > address).unwrap_or(bytes.len()).min(bytes.len());
        let size = size.max(stored).next_multiple_of(PAGE).min(end.saturating_sub(address));
        put(header.sections + index * 40 + 16, &number(size));
        put(header.sections + index * 40 + 20, &number(address));
    }
    Some(made)
}

/// Code without a header gets one, so that it can be taken apart like a program.
pub fn dressed(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    const HEADERS: usize = 0x200;
    let Some((Piece::Code { is_64 }, address)) = piece(name) else { return None };
    let begin = bytes.iter().position(|byte| *byte != 0)?;
    let base = address.checked_sub(PAGE as u64)?;
    let mut made = vec![0; HEADERS];
    let mut put = |at: usize, value: &[u8]| if let Some(place) = made.get_mut(at..at + value.len()) { place.copy_from_slice(value) };
    let number = |value: usize| u32::try_from(value).map(u32::to_le_bytes).ok();
    let options = if is_64 { 240 } else { 224 };
    put(0, b"MZ");
    put(0x3c, &[0x40]);
    put(0x40, b"PE\0\0");
    put(0x44, &if is_64 { 0x8664u16 } else { 0x14c }.to_le_bytes());
    put(0x46, &[1]);
    put(0x54, &[options]);
    put(0x56, &0x22u16.to_le_bytes());
    put(0x58, &if is_64 { 0x20bu16 } else { 0x10b }.to_le_bytes());
    put(0x58 + 16, &number(PAGE + begin)?);
    if is_64 { put(0x58 + 24, &base.to_le_bytes()) } else { put(0x58 + 28, &u32::try_from(base).ok()?.to_le_bytes()) }
    put(0x58 + 32, &number(PAGE)?);
    put(0x58 + 36, &number(HEADERS)?);
    put(0x58 + 56, &number((PAGE + bytes.len()).next_multiple_of(PAGE))?);
    put(0x58 + 60, &number(HEADERS)?);
    put(0x58 + if is_64 { 108 } else { 92 }, &[16]);
    let section = 0x58 + usize::from(options);
    put(section, b"memory");
    put(section + 8, &number(bytes.len())?);
    put(section + 12, &number(PAGE)?);
    put(section + 16, &number(bytes.len())?);
    put(section + 20, &number(HEADERS)?);
    put(section + 36, &0xe000_0020u32.to_le_bytes());
    made.extend_from_slice(bytes);
    Some(made)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::code;

    /// The way Windows would lay it out.
    fn mapped(file: &[u8]) -> Vec<u8> {
        let header = Header::read(file).unwrap();
        let mut all = vec![0; header.size];
        all[..header.headers].copy_from_slice(&file[..header.headers]);
        for index in 0..header.count {
            let [size, address, stored, place] = header.section(file, index).unwrap();
            let size = size.min(stored);
            all[address..address + size].copy_from_slice(&file[place..place + size]);
        }
        all
    }

    #[test]
    fn finds_and_rebuilds_programs() {
        for library in [r"C:\Windows\System32\version.dll", r"C:\Windows\SysWOW64\version.dll", r"C:\Windows\System32\winhttp.dll", r"C:\Windows\System32\msvcrt.dll"] {
            let file = std::fs::read(library).unwrap();
            let header = Header::read(&file).unwrap();
            // Some have the same layout in the file and in memory.
            let is_same = (0..header.count).all(|index| header.section(&file, index).is_some_and(|[_, address, _, place]| address == place));
            let loaded = mapped(&file);
            let mut memory = vec![1; 5000];
            memory.extend(b"MZ but nothing else");
            memory.resize(3 * PAGE, 0);
            let first = memory.len();
            memory.extend(&loaded);
            memory.extend([7; 100]);
            let second = memory.len();
            memory.extend(&file);
            memory.extend(&file[..PAGE]);
            memory.resize(memory.len() + 0x20_0000, 0);
            let found = programs(&memory);
            assert_eq!(found.len(), 2, "{found:?}");
            assert_eq!(found[0], Inlay { at: first, size: loaded.len(), is_mapped: true });
            assert_eq!((found[1].at, found[1].is_mapped), (second, is_same), "{library}");
            // The names of its functions are still found, at the addresses it had.
            let again = readable(&loaded, "app.exe 1 0x12340000.mapped");
            let (own, before) = (crate::bytes_named(&again, "x"), crate::bytes_named(&file, "x"));
            assert_eq!(own.exports.iter().map(|export| &export.name).collect::<Vec<_>>(), before.exports.iter().map(|export| &export.name).collect::<Vec<_>>());
            assert_eq!(own.imports.len(), before.imports.len());
            assert!(own.exports.iter().filter(|export| export.other.is_none()).all(|export| (0x1234_0000..0x1234_0000 + header.size as u64).contains(&export.address)), "{:?}", own.exports);
            assert!(code::functions(&again).functions.len() > 10);
        }
    }

    #[test]
    fn takes_bare_code_apart() {
        // add ecx, 5; mov eax, ecx; ret, after some nothing.
        let code = [0, 0, 0, 0x83, 0xc1, 5, 0x89, 0xc8, 0xc3];
        for ending in ["code64", "code32"] {
            let made = dressed(&code, &format!("app.exe 1 0x5550000.{ending}")).unwrap();
            let found = code::functions(&made).functions;
            assert_eq!((found[0].address, found[0].size), (0x555_0003, 6), "{found:?}");
        }
        assert!(dressed(&code, "app.exe").is_none());
    }

    #[test]
    fn survives_damage() {
        let mut memory = mapped(&std::fs::read(r"C:\Windows\System32\version.dll").unwrap());
        let mut seed = 7u32;
        for _ in 0..3000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let at = seed as usize >> 8;
            memory[at % 1024] = seed as u8;
            programs(&memory);
            readable(&memory, "a 0x10000.mapped");
        }
    }
}
