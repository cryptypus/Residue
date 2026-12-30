//! The one file with all scripts of an Electron app.

use serde_json::Value;

use super::{Hands, give};

fn header(bytes: &[u8]) -> Option<(&[u8], usize)> {
    let number = |at: usize| Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize);
    let (size, length) = (number(4)?, number(12)?);
    (number(0)? == 4 && length < size).then_some(())?;
    Some((bytes.get(16..16 + length)?, 8 + size))
}

pub fn is_asar(bytes: &[u8]) -> bool {
    header(bytes).is_some_and(|(text, _)| text.starts_with(b"{\"files\":"))
}

fn list<'v>(folder: &'v Value, above: &str, depth: usize, found: &mut Vec<(String, &'v Value)>) {
    for (name, entry) in folder.get("files").and_then(Value::as_object).into_iter().flatten() {
        let path = if above.is_empty() { name.clone() } else { format!("{above}/{name}") };
        if entry.get("files").is_some() {
            if depth < 60 {
                list(entry, &path, depth + 1, found);
            }
        } else {
            found.push((path, entry));
        }
    }
}

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    let Some((text, start)) = header(bytes) else { return };
    let Ok(all) = serde_json::from_slice::<Value>(text) else { return hands.gap("The archive is damaged") };
    let mut files = Vec::new();
    list(&all, "", 0, &mut files);
    for (index, (name, entry)) in files.iter().enumerate() {
        if hands.is_done() {
            return;
        }
        let size = entry.get("size").and_then(Value::as_u64).unwrap_or(0) as usize;
        let place = entry.get("offset").and_then(Value::as_str).and_then(|text| text.parse::<usize>().ok());
        // Without a place it lies in a folder next to the archive.
        match place.and_then(|place| bytes.get(start.checked_add(place)?..)?.get(..size)) {
            Some(own) => give(hands, index, name, own),
            None if place.is_some() => hands.gap("The archive is damaged"),
            None => hands.gap("Files next to the archive"),
        }
    }
}
