//! Office documents: macros as text, embedded files, and the streams of the old format.

use std::io::{Cursor, Read};

use super::{Hands, MOST_ONE, archives, give, pdf};
use crate::kind;

type Compound<'a> = cfb::CompoundFile<Cursor<&'a [u8]>>;

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    match bytes {
        [b'%', b'P', b'D', b'F', ..] => pdf::open(bytes, hands),
        [b'P', b'K', ..] => archives::open(bytes, "", hands),
        [0xd0, 0xcf, ..] => compound(bytes, hands),
        [b'{', b'\\', b'r', b't', ..] => rich(bytes, hands),
        _ if is_notebook(bytes) => notebook(bytes, hands),
        _ => {}
    }
}

fn stream(file: &mut Compound, path: &str) -> Option<Vec<u8>> {
    let mut found = Vec::new();
    file.open_stream(path).ok()?.take(MOST_ONE).read_to_end(&mut found).ok()?;
    Some(found)
}

fn compound(bytes: &[u8], hands: &mut dyn Hands) {
    let Ok(mut file) = Compound::open(Cursor::new(bytes)) else { return hands.gap("The document is damaged") };
    let mut index = 0;
    for (name, text) in macros(bytes) {
        give(hands, index, &format!("{name}.bas"), text.as_bytes());
        index += 1;
    }
    let paths: Vec<String> = file.walk().filter(cfb::Entry::is_stream).map(|entry| entry.path().to_string_lossy().into_owned()).collect();
    for path in paths {
        if hands.is_done() {
            return;
        }
        let name = path.trim_start_matches(['/', '\\']).replace(|letter: char| letter.is_control(), "");
        if hands.wants(index, &name, None) {
            match stream(&mut file, &path) {
                Some(found) => match name.ends_with("Ole10Native").then(|| embedded(&found)).flatten() {
                    Some((_, own)) => hands.take(index, Ok(own)),
                    None => hands.take(index, Ok(&found)),
                },
                None => hands.take(index, Err("The document is damaged".to_owned())),
            }
        }
        index += 1;
    }
}

/// A file that was dropped into a document: its name and its bytes.
fn embedded(bytes: &[u8]) -> Option<(String, &[u8])> {
    let mut at = 6;
    let mut text = |bytes: &[u8]| {
        let rest = bytes.get(at..)?;
        let end = rest.iter().take(1000).position(|byte| *byte == 0)?;
        at += end + 1;
        Some(String::from_utf8_lossy(&rest[..end]).into_owned())
    };
    let name = text(bytes)?;
    text(bytes)?;
    let four = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    let path = four(at + 4)?;
    let start = at.checked_add(8)?.checked_add(path)?;
    let own = bytes.get(start.checked_add(4)?..)?;
    own.get(..four(start)?).map(|own| (name, own))
}

/// Text that Office packs in its own way.
fn unpack(bytes: &[u8]) -> Option<Vec<u8>> {
    let (1, mut rest) = bytes.split_first().map(|(first, rest)| (*first, rest))? else { return None };
    let mut found: Vec<u8> = Vec::new();
    while let Some(head) = rest.first_chunk::<2>().map(|two| usize::from(u16::from_le_bytes(*two))) {
        let size = ((head & 0xfff) + 3).min(rest.len());
        let chunk = &rest[2.min(size)..size];
        rest = &rest[size..];
        if head >> 15 == 0 {
            found.extend_from_slice(chunk);
            continue;
        }
        let start = found.len();
        let mut at = 0;
        'chunk: while at < chunk.len() {
            let flags = chunk[at];
            at += 1;
            for bit in 0..8 {
                if at >= chunk.len() {
                    break 'chunk;
                }
                if flags >> bit & 1 == 0 {
                    found.push(chunk[at]);
                    at += 1;
                    continue;
                }
                let token = usize::from(u16::from_le_bytes(*chunk.get(at..)?.first_chunk()?));
                at += 2;
                let here = found.len() - start;
                let bits = (usize::BITS - here.max(1).saturating_sub(1).leading_zeros()).max(4);
                let length = (token & (0xffff >> bits)) + 3;
                let back = (token >> (16 - bits)) + 1;
                if back > here {
                    return None;
                }
                for _ in 0..length {
                    found.push(found[found.len() - back]);
                }
            }
        }
        if found.len() > 64 << 20 {
            break;
        }
    }
    Some(found)
}

/// Sheets of an old workbook that are programs, and whether somebody hid them.
pub fn has_macro_sheet(bytes: &[u8]) -> Vec<String> {
    let book = Compound::open(Cursor::new(bytes)).ok().and_then(|mut file| stream(&mut file, "/Workbook").or_else(|| stream(&mut file, "/Book")));
    let (book, mut at, mut found) = (book.unwrap_or_default(), 0, Vec::new());
    while let Some([kind, more, low, high]) = book.get(at..).and_then(|rest| rest.first_chunk::<4>()).copied() {
        let data = book.get(at + 4..).unwrap_or_default();
        at += 4 + usize::from(u16::from_le_bytes([low, high]));
        match (u16::from_le_bytes([kind, more]), data) {
            // Four bytes of its place, then whether it is hidden and what it is.
            (0x85, [_, _, _, _, hidden, 1, size, _, name @ ..]) => {
                let name: String = name.iter().take(usize::from(*size)).filter(|letter| (32..127).contains(*letter)).map(|letter| char::from(*letter)).collect();
                found.push(if hidden & 3 == 0 { name } else { format!("{name} (hidden)") });
            }
            // The first part of the book has them all.
            (0x0a, _) => break,
            _ => {}
        }
    }
    found
}

/// Every module with macros: its name and its text.
pub fn macros(bytes: &[u8]) -> Vec<(String, String)> {
    let Ok(mut file) = Compound::open(Cursor::new(bytes)) else { return vec![] };
    let folders: Vec<String> = file.walk().filter(cfb::Entry::is_stream).map(|entry| entry.path().to_string_lossy().into_owned())
        .filter_map(|path| path.strip_suffix("dir").filter(|folder| folder.ends_with(['/', '\\'])).map(str::to_owned)).collect();
    let mut all = Vec::new();
    for folder in folders {
        let Some(list) = stream(&mut file, &format!("{folder}dir")).and_then(|bytes| unpack(&bytes)) else { continue };
        let (mut at, mut name, mut place) = (0, String::new(), String::new());
        while let Some(head) = list.get(at..at + 6) {
            let kind = u16::from_le_bytes([head[0], head[1]]);
            // The version has a size that is too small by two.
            let size = u32::from_le_bytes([head[2], head[3], head[4], head[5]]) as usize + if kind == 9 { 2 } else { 0 };
            let Some(data) = at.checked_add(6 + size).and_then(|end| list.get(at + 6..end)) else { break };
            at += 6 + size;
            let wide = || String::from_utf16_lossy(&data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>());
            match kind {
                0x19 => name = String::from_utf8_lossy(data).into_owned(),
                0x47 => name = wide(),
                0x1a => place = String::from_utf8_lossy(data).into_owned(),
                0x32 => place = wide(),
                0x31 if data.len() == 4 => {
                    let start = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
                    let text = stream(&mut file, &format!("{folder}{place}")).and_then(|bytes| bytes.get(start..).and_then(unpack));
                    // Modules without any code hold only their attributes.
                    if let Some(text) = text.map(|text| String::from_utf8_lossy(&text).into_owned()) && text.lines().any(|line| !line.trim().is_empty() && !line.starts_with("Attribute ") && !line.starts_with("Option ")) {
                        all.push((name.clone(), text));
                    }
                }
                _ => {}
            }
            if all.len() > 2000 {
                break;
            }
        }
    }
    all
}

/// Objects in rich text are written as digits.
fn rich(bytes: &[u8], hands: &mut dyn Hands) {
    let mark = b"\\objdata";
    let mut at = 0;
    let mut index = 0;
    while let Some(place) = bytes[at..].windows(mark.len()).position(|part| part == mark) {
        at += place + mark.len();
        let (mut digits, mut depth) = (Vec::new(), 0);
        let mut rest = bytes[at..].iter().copied().peekable();
        while let Some(byte) = rest.next() {
            match byte {
                b'{' => depth += 1,
                b'}' if depth == 0 => break,
                b'}' => depth -= 1,
                // Words are put in between so that nobody finds the digits.
                b'\\' => while rest.peek().is_some_and(u8::is_ascii_alphanumeric) { rest.next(); },
                _ => if let Some(digit) = char::from(byte).to_digit(16) { digits.push(digit as u8) },
            }
        }
        let data: Vec<u8> = digits.as_chunks::<2>().0.iter().map(|pair| pair[0] << 4 | pair[1]).collect();
        let (name, own) = object(&data).unwrap_or_else(|| ("Object".to_owned(), &data));
        match (name == "Package").then(|| embedded(own)).flatten() {
            Some((name, own)) => give(hands, index, &name, own),
            None => give(hands, index, &name, own),
        }
        index += 1;
        if hands.is_done() {
            return;
        }
    }
}

/// The name of its program and its data.
fn object(bytes: &[u8]) -> Option<(String, &[u8])> {
    let four = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    let mut at = 8;
    let length = four(at)?;
    let name = String::from_utf8_lossy(bytes.get(12..12usize.checked_add(length)?)?).trim_end_matches('\0').to_owned();
    at += 4 + length;
    for _ in 0..2 {
        at = at.checked_add(4 + four(at)?)?;
    }
    let own = bytes.get(at.checked_add(4)?..)?;
    Some((name, own.get(..four(at)?).unwrap_or(own)))
}

const NOTEBOOK: [u8; 8] = [0xe4, 0x52, 0x5c, 0x7b, 0x8c, 0xd8, 0xa7, 0x4d];
const NOTEBOOK_FILE: [u8; 16] = [0xe7, 0x16, 0xe3, 0xbd, 0x65, 0x26, 0x11, 0x45, 0xa4, 0xc4, 0x8d, 0x4d, 0x0b, 0x7a, 0x9e, 0xac];

pub fn is_notebook(bytes: &[u8]) -> bool {
    bytes.starts_with(&NOTEBOOK)
}

fn notebook(bytes: &[u8], hands: &mut dyn Hands) {
    let mut at = 0;
    let mut index = 0;
    while let Some(place) = bytes[at..].windows(16).position(|part| part == NOTEBOOK_FILE) {
        at += place + 16;
        let Some(size) = bytes.get(at..).and_then(|rest| rest.first_chunk()).map(|eight| u64::from_le_bytes(*eight) as usize) else { return };
        let Some(own) = bytes.get(at + 20..).and_then(|rest| rest.get(..size)) else { continue };
        give(hands, index, &format!("Attachment {} ({})", index + 1, kind::detect(own, "").1), own);
        index += 1;
        at += 20 + size;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn office_text_unpacks() {
        // The example of the description of this format.
        let packed = [0x01, 0x2F, 0xB0, 0x00, 0x23, 0x61, 0x61, 0x61, 0x62, 0x63, 0x64, 0x65, 0x82, 0x66, 0x00, 0x70, 0x61, 0x67, 0x68, 0x69, 0x6A, 0x01, 0x38, 0x08, 0x61, 0x6B, 0x6C, 0x00, 0x30, 0x6D, 0x6E, 0x6F, 0x70, 0x06, 0x71, 0x02, 0x70, 0x04, 0x10, 0x72, 0x73, 0x74, 0x75, 0x76, 0x10, 0x77, 0x78, 0x79, 0x7A, 0x00, 0x3C];
        assert_eq!(unpack(&packed).map(|text| String::from_utf8(text).unwrap()).as_deref(), Some("#aaabcdefaaaaghijaaaaaklaaamnopqaaaaaaaaaaaarstuvwxyzaaa"));
    }
}
