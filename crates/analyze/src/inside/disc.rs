//! Disk images as they are on CDs. Files in them do not carry the mark of the internet.

use std::collections::HashSet;

use super::{Hands, give};

const BLOCK: usize = 2048;

pub fn is_disc(bytes: &[u8]) -> bool {
    bytes.get(16 * BLOCK + 1..).is_some_and(|rest| rest.starts_with(b"CD001"))
}

fn four(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..).and_then(|rest| rest.first_chunk()).map_or(0, |four| u32::from_le_bytes(*four) as usize)
}

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    let volumes: Vec<&[u8]> = (16..64).map_while(|number| bytes.get(number * BLOCK..(number + 1) * BLOCK)).take_while(|volume| &volume[1..6] == b"CD001" && volume[0] != 255).collect();
    // Long names are in the second list, if there is one.
    let long = volumes.iter().find(|volume| volume[0] == 2 && matches!(&volume[88..91], b"%/@" | b"%/C" | b"%/E"));
    let Some(volume) = long.or(volumes.iter().find(|volume| volume[0] == 1)) else { return hands.gap("The disk image is damaged") };
    let mut folders = vec![(four(volume, 156 + 2), four(volume, 156 + 10), String::new())];
    let mut seen = HashSet::new();
    let mut files = Vec::new();
    while let Some((block, size, path)) = folders.pop() {
        // A damaged image can point in circles.
        if !seen.insert(block) || seen.len() > 20_000 {
            continue;
        }
        let Some(list) = bytes.get(block.saturating_mul(BLOCK)..).map(|rest| &rest[..rest.len().min(size)]) else { continue };
        for part in list.chunks(BLOCK) {
            let mut at = 0;
            while let Some(length) = part.get(at).map(|length| usize::from(*length)).filter(|length| *length > 33) {
                let Some(entry) = part.get(at..at + length) else { break };
                at += length;
                let Some(name) = entry.get(33..33 + usize::from(entry[32])).filter(|name| !matches!(name, [0 | 1])) else { continue };
                let name = if long.is_some() { String::from_utf16_lossy(&name.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect::<Vec<_>>()) } else { String::from_utf8_lossy(name).into_owned() };
                let name = name.split(';').next().unwrap_or_default().trim_end_matches('.').to_owned();
                let path = if path.is_empty() { name } else { format!("{path}/{name}") };
                if entry[25] & 2 != 0 {
                    folders.push((four(entry, 2), four(entry, 10), path));
                } else {
                    files.push((path, four(entry, 2), four(entry, 10)));
                }
            }
        }
    }
    if files.is_empty() {
        hands.gap("Files of this disk image are in a list that is not known here");
    }
    for (index, (name, block, size)) in files.iter().enumerate() {
        if hands.is_done() {
            return;
        }
        match bytes.get(block.saturating_mul(BLOCK)..).and_then(|rest| rest.get(..*size)) {
            Some(own) => give(hands, index, name, own),
            None => hands.gap("The disk image is cut off"),
        }
    }
}
