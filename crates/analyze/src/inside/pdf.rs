//! PDF: its objects, also the packed ones, its scripts and the files in it.

use std::{collections::HashMap, io::Read};

use regex::bytes::Regex;

use super::{Hands, give};

struct Stream {
    number: u32,
    /// The part in front of it, which says what it is.
    about: Vec<u8>,
    bytes: Vec<u8>,
    is_whole: bool,
}

struct Pdf {
    /// Everything that is not a stream, also from packed objects.
    objects: HashMap<u32, Vec<u8>>,
    order: Vec<u32>,
    streams: Vec<Stream>,
}

const MOST: usize = 256 << 20;

fn place(bytes: &[u8], mark: &[u8]) -> Option<usize> {
    bytes.windows(mark.len()).position(|part| part == mark)
}

/// Names can be written with numbers for letters: "/J#61vaScript".
fn plain_names(bytes: &[u8]) -> Vec<u8> {
    let mut found = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let byte = (bytes[at] == b'#').then(|| bytes.get(at + 1..at + 3)).flatten().and_then(|two| std::str::from_utf8(two).ok()).and_then(|two| u8::from_str_radix(two, 16).ok());
        found.push(byte.unwrap_or(bytes[at]));
        at += if byte.is_some() { 3 } else { 1 };
    }
    found
}

fn number(about: &[u8], name: &str) -> Option<usize> {
    let hit = Regex::new(&format!(r"/{name}\s+(\d{{1,9}})\b")).ok()?.captures(about)?;
    std::str::from_utf8(&hit[1]).ok()?.parse().ok()
}

fn lzw(bytes: &[u8]) -> Vec<u8> {
    let mut found: Vec<u8> = Vec::new();
    let mut table: Vec<(usize, usize)> = Vec::new();
    let (mut bits, mut have, mut width) = (0u32, 0, 9);
    let mut before: Option<(usize, usize)> = None;
    for byte in bytes {
        bits = bits << 8 | u32::from(*byte);
        have += 8;
        if have < width {
            continue;
        }
        have -= width;
        let code = (bits >> have & ((1 << width) - 1)) as usize;
        match code {
            256 => {
                table.clear();
                before = None;
                width = 9;
                continue;
            }
            257 => break,
            _ => {}
        }
        let start = found.len();
        if code < 256 {
            found.push(code as u8);
        } else if let Some((from, length)) = table.get(code - 258).copied() {
            for step in 0..length {
                found.push(found[from + step]);
            }
        } else if let Some((from, length)) = before {
            for step in 0..length {
                found.push(found[from + step]);
            }
            found.push(found[from]);
        } else {
            break;
        }
        if let Some((from, length)) = before && table.len() < 4096 - 258 {
            table.push((from, length + 1));
        }
        before = Some((start, found.len() - start));
        width = match table.len() + 259 { ..=511 => 9, 512..=1023 => 10, 1024..=2047 => 11, _ => 12 };
        if found.len() > MOST {
            break;
        }
    }
    found
}

fn ascii85(bytes: &[u8]) -> Vec<u8> {
    let mut found = Vec::new();
    let mut group = Vec::new();
    for byte in bytes.iter().copied().take_while(|byte| *byte != b'~') {
        match byte {
            b'z' if group.is_empty() => found.extend([0; 4]),
            b'!'..=b'u' => group.push(u32::from(byte - b'!')),
            _ => {}
        }
        if group.len() == 5 {
            found.extend(group.drain(..).fold(0u32, |all, digit| all.wrapping_mul(85).wrapping_add(digit)).to_be_bytes());
        }
    }
    if group.len() > 1 {
        let count = group.len() - 1;
        group.resize(5, 84);
        found.extend(&group.iter().fold(0u32, |all, digit| all.wrapping_mul(85).wrapping_add(*digit)).to_be_bytes()[..count]);
    }
    found
}

fn digits(bytes: &[u8]) -> Vec<u8> {
    let all: Vec<u8> = bytes.iter().take_while(|byte| **byte != b'>').filter_map(|byte| char::from(*byte).to_digit(16)).map(|digit| digit as u8).collect();
    all.chunks(2).map(|pair| pair[0] << 4 | pair.get(1).unwrap_or(&0)).collect()
}

/// Rows of numbers are stored as differences to the row above.
fn undo_rows(bytes: Vec<u8>, about: &[u8]) -> Vec<u8> {
    if number(about, "Predictor").is_none_or(|kind| kind < 10) {
        return bytes;
    }
    let width = (number(about, "Columns").unwrap_or(1) * number(about, "Colors").unwrap_or(1) * number(about, "BitsPerComponent").unwrap_or(8)).div_ceil(8).clamp(1, 1 << 20);
    let step = (number(about, "Colors").unwrap_or(1) * number(about, "BitsPerComponent").unwrap_or(8)).div_ceil(8).max(1);
    let mut above = vec![0u8; width];
    let mut found = Vec::with_capacity(bytes.len());
    for row in bytes.chunks(width + 1) {
        let mut now = row[1..].to_vec();
        for at in 0..now.len() {
            let left = if at >= step { now[at - step] } else { 0 };
            let corner = if at >= step { above[at - step] } else { 0 };
            now[at] = now[at].wrapping_add(match row[0] {
                1 => left,
                2 => above[at],
                3 => ((u16::from(left) + u16::from(above[at])) / 2) as u8,
                4 => {
                    let (a, b, c) = (i32::from(left), i32::from(above[at]), i32::from(corner));
                    let guess = a + b - c;
                    let (da, db, dc) = ((guess - a).abs(), (guess - b).abs(), (guess - c).abs());
                    if da <= db && da <= dc { left } else if db <= dc { above[at] } else { corner }
                }
                _ => 0,
            });
        }
        found.extend_from_slice(&now);
        now.resize(width, 0);
        above = now;
    }
    found
}

/// Undoes all layers. False if one of them is not known.
fn decode(about: &[u8], raw: &[u8]) -> (Vec<u8>, bool) {
    let filters = Regex::new(r"/(FlateDecode|Fl|LZWDecode|LZW|ASCIIHexDecode|AHx|ASCII85Decode|A85|RunLengthDecode|RL|DCTDecode|DCT|JPXDecode|JBIG2Decode|CCITTFaxDecode|CCF|Crypt)\b").expect("constant");
    let mut bytes = raw.to_vec();
    for filter in filters.captures_iter(about) {
        bytes = match &filter[1] {
            b"FlateDecode" | b"Fl" => {
                let mut found = Vec::new();
                let _ = flate2::read::ZlibDecoder::new(bytes.as_slice()).take(MOST as u64).read_to_end(&mut found);
                if found.is_empty() && bytes.len() > 2 {
                    let _ = flate2::read::DeflateDecoder::new(&bytes[2..]).take(MOST as u64).read_to_end(&mut found);
                }
                if found.is_empty() && bytes.len() > 8 {
                    return (bytes, false);
                }
                undo_rows(found, about)
            }
            b"LZWDecode" | b"LZW" => undo_rows(lzw(&bytes), about),
            b"ASCIIHexDecode" | b"AHx" => digits(&bytes),
            b"ASCII85Decode" | b"A85" => ascii85(bytes.strip_prefix(b"<~").unwrap_or(&bytes)),
            b"RunLengthDecode" | b"RL" => {
                let mut found = Vec::new();
                let mut rest = bytes.as_slice();
                while let Some((length, next)) = rest.split_first().filter(|(length, _)| **length != 128) {
                    let count = if *length < 128 { usize::from(*length) + 1 } else { 257 - usize::from(*length) };
                    if *length < 128 {
                        found.extend_from_slice(&next[..count.min(next.len())]);
                        rest = &next[count.min(next.len())..];
                    } else {
                        found.extend(std::iter::repeat_n(next.first().copied().unwrap_or(0), count));
                        rest = next.get(1..).unwrap_or_default();
                    }
                }
                found
            }
            // Pictures stay as they are.
            _ => return (bytes, !matches!(&filter[1], b"Crypt")),
        };
    }
    (bytes, true)
}

fn read(bytes: &[u8]) -> Pdf {
    let start = Regex::new(r"(?-u)\b(\d{1,10})\s+\d{1,5}\s+obj\b").expect("constant");
    let mut pdf = Pdf { objects: HashMap::new(), order: vec![], streams: vec![] };
    let mut unpacked = 0;
    let mut at = 0;
    while let Some(hit) = start.captures_at(bytes, at) {
        let id = std::str::from_utf8(&hit[1]).ok().and_then(|text| text.parse().ok()).unwrap_or(0);
        let from = hit.get(0).map_or(at, |all| all.end());
        // The next object ends this one, if it does not end itself.
        let rest = &bytes[from..];
        let end = place(rest, b"endobj").unwrap_or(rest.len());
        let mark = place(&rest[..end], b"stream");
        let about = plain_names(&rest[..mark.unwrap_or(end)]);
        at = from + end;
        if let Some(mark) = mark {
            let mut data = from + mark + 6;
            data += usize::from(bytes.get(data) == Some(&b'\r'));
            data += usize::from(bytes.get(data) == Some(&b'\n'));
            // Its length can be wrong, on purpose too.
            let told = number(&about, "Length").filter(|length| bytes.get(data.saturating_add(*length)..).is_some_and(|rest| rest.iter().take(20).position(|byte| *byte == b'e').is_some_and(|place| rest[place..].starts_with(b"endstream"))));
            let length = told.unwrap_or_else(|| place(&bytes[data.min(bytes.len())..], b"endstream").unwrap_or(0));
            let raw = bytes.get(data..data + length).unwrap_or_default();
            at = at.max(data + length);
            if unpacked < MOST * 2 && pdf.streams.len() < 50_000 {
                let (own, is_whole) = decode(&about, raw);
                unpacked += own.len();
                pdf.streams.push(Stream { number: id, about: about.clone(), bytes: own, is_whole });
            }
        }
        if pdf.objects.insert(id, about).is_none() {
            pdf.order.push(id);
        }
        if pdf.order.len() > 500_000 {
            break;
        }
    }
    // Objects can be packed together in a stream.
    let mut more = Vec::new();
    for stream in pdf.streams.iter().filter(|stream| place(&stream.about, b"/ObjStm").is_some()) {
        let (Some(count), Some(first)) = (number(&stream.about, "N"), number(&stream.about, "First")) else { continue };
        let Some(head) = stream.bytes.get(..first) else { continue };
        let numbers: Vec<usize> = String::from_utf8_lossy(head).split_whitespace().take(count.min(100_000) * 2).filter_map(|text| text.parse().ok()).collect();
        for (index, pair) in numbers.as_chunks::<2>().0.iter().enumerate() {
            let end = numbers.get(index * 2 + 3).map_or(stream.bytes.len(), |next| first + next);
            if let Some(own) = stream.bytes.get(first + pair[1]..end.min(stream.bytes.len())) {
                more.push((pair[0] as u32, plain_names(own)));
            }
        }
    }
    for (id, own) in more {
        if pdf.objects.insert(id, own).is_none() {
            pdf.order.push(id);
        }
    }
    pdf
}

/// A text in brackets or in digits.
fn text(bytes: &[u8]) -> Option<Vec<u8>> {
    let (first, rest) = bytes.split_first()?;
    let raw = match first {
        b'<' if rest.first() != Some(&b'<') => digits(rest),
        b'(' => {
            let (mut found, mut depth, mut at) = (Vec::new(), 0, 0);
            while let Some(byte) = rest.get(at) {
                at += 1;
                match byte {
                    b'(' => depth += 1,
                    b')' if depth == 0 => break,
                    b')' => depth -= 1,
                    b'\\' => {
                        let next = *rest.get(at)?;
                        at += 1;
                        match next {
                            b'n' => found.push(b'\n'),
                            b'r' => found.push(b'\r'),
                            b't' => found.push(b'\t'),
                            b'0'..=b'7' => {
                                let mut value = u32::from(next - b'0');
                                while let Some(digit) = rest.get(at).filter(|digit| (b'0'..=b'7').contains(digit)).filter(|_| value < 32) {
                                    value = value * 8 + u32::from(digit - b'0');
                                    at += 1;
                                }
                                found.push(value as u8);
                            }
                            b'\r' | b'\n' => {}
                            other => found.push(other),
                        }
                        continue;
                    }
                    _ => {}
                }
                found.push(*byte);
            }
            found
        }
        _ => return None,
    };
    Some(match raw.strip_prefix(b"\xfe\xff") {
        Some(wide) => String::from_utf16_lossy(&wide.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect::<Vec<_>>()).into_bytes(),
        None => raw,
    })
}

/// All objects as plain text, for a search in them.
pub fn plain(bytes: &[u8]) -> (Vec<u8>, bool) {
    let pdf = read(bytes);
    let mut all = Vec::new();
    for id in &pdf.order {
        all.extend_from_slice(&pdf.objects[id]);
        all.push(b'\n');
    }
    // What stands behind the objects says whether it is locked.
    all.extend_from_slice(&plain_names(&bytes[bytes.len().saturating_sub(4096)..]));
    (all, pdf.streams.iter().all(|stream| stream.is_whole))
}

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    let pdf = read(bytes);
    let script = Regex::new(r"/JS\s*(?:(\d{1,10})\s+\d{1,5}\s+R|([(<]))").expect("constant");
    let file = Regex::new(r"/EF\s*<<[^>]{0,200}?/U?F\s+(\d{1,10})\s+\d{1,5}\s+R").expect("constant");
    let name = Regex::new(r"/U?F\s*([(<])").expect("constant");
    let (mut scripts, mut names) = (Vec::new(), HashMap::new());
    let mut index = 0;
    for id in &pdf.order {
        let own = &pdf.objects[id];
        for hit in script.captures_iter(own) {
            if let Some(other) = hit.get(1).and_then(|other| std::str::from_utf8(other.as_bytes()).ok()?.parse::<u32>().ok()) {
                scripts.push(other);
            } else if let Some(code) = hit.get(2).and_then(|start| text(&own[start.start()..])) {
                give(hands, index, &format!("Script in object {id}.js"), &code);
                index += 1;
            }
        }
        if let Some(target) = file.captures(own).and_then(|hit| std::str::from_utf8(&hit[1]).ok()?.parse::<u32>().ok()) {
            let name = name.captures(own).and_then(|hit| text(&own[hit.get(1)?.start()..])).map(|name| String::from_utf8_lossy(&name).into_owned());
            names.insert(target, name.unwrap_or_else(|| "Embedded file".to_owned()));
        }
    }
    // A script can be a text of its own.
    for id in &scripts {
        if let Some(code) = pdf.objects.get(id).and_then(|own| text(own.trim_ascii_start())) {
            give(hands, index, &format!("Script in object {id}.js"), &code);
            index += 1;
        }
    }
    for stream in &pdf.streams {
        if hands.is_done() {
            return;
        }
        let own = names.get(&stream.number).cloned();
        let title = if let Some(name) = own { name } else if scripts.contains(&stream.number) { format!("Script in object {}.js", stream.number) } else { String::new() };
        // Pages, fonts and pictures are in every document.
        if !title.is_empty() {
            give(hands, index, &title, &stream.bytes);
        }
        index += 1;
    }
}
