//! Every readable text in a file, with its place.

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Text {
    pub place: u64,
    pub value: String,
    /// Two bytes for a letter, as Windows writes it.
    pub is_wide: bool,
}

const LEAST: usize = 5;
const LONGEST: usize = 4000;
const MOST: usize = 400_000;
const PART: usize = 4 << 20;

fn is_letter(byte: u8) -> bool {
    (32..127).contains(&byte) || byte == b'\t'
}

/// All of them, in order. False if there are more than were kept.
pub fn texts(bytes: &[u8]) -> (Vec<Text>, bool) {
    let mut all: Vec<Text> = (0..bytes.len().div_ceil(PART)).into_par_iter().flat_map_iter(|part| {
        let (from, to) = (part * PART, ((part + 1) * PART).min(bytes.len()));
        let mut found = Vec::new();
        // A text belongs to the part where it begins.
        let mut at = from;
        if from > 0 && is_letter(bytes[from - 1]) {
            at += bytes[from..].iter().take_while(|byte| is_letter(**byte)).count();
        }
        while at < to {
            let length = bytes[at..].iter().take(LONGEST).take_while(|byte| is_letter(**byte)).count();
            if length >= LEAST {
                found.push(Text { place: at as u64, value: String::from_utf8_lossy(&bytes[at..at + length]).into_owned(), is_wide: false });
            }
            at += length.max(1);
        }
        for shift in [0, 1] {
            let mut at = from + shift;
            let is_pair = |at: usize| bytes.get(at..at + 2).is_some_and(|pair| pair[1] == 0 && is_letter(pair[0]));
            while from > 0 && at < to && is_pair(at) && is_pair(at - 2 * usize::from(at >= 2)) {
                at += 2;
            }
            let mut next = at;
            while next < to {
                let at = next;
                let length = bytes[at..].as_chunks::<2>().0.iter().take(LONGEST).take_while(|pair| pair[1] == 0 && is_letter(pair[0])).count();
                // The end of a narrow text looks like the first letter of a wide one.
                let skip = usize::from(length > 0 && at > 0 && is_letter(bytes[at - 1]));
                let (at, length) = (at + skip * 2, length - skip);
                if length >= LEAST {
                    found.push(Text { place: at as u64, value: bytes[at..at + length * 2].iter().step_by(2).map(|byte| char::from(*byte)).collect(), is_wide: true });
                }
                next = at + length.max(1) * 2;
            }
        }
        found
    }).collect();
    let is_whole = all.len() <= MOST;
    all.par_sort_unstable_by_key(|text| text.place);
    // What looks random is nearly always part of the code. It goes first if there is too much.
    if !is_whole {
        all.retain(|text| text.is_wide || text.value.len() > 7);
        all.truncate(MOST);
    }
    (all, is_whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_whole_wherever_they_are() {
        let mut bytes = vec![1u8; PART - 3];
        bytes.extend(b"across the edge\0");
        bytes.extend("wide one".encode_utf16().flat_map(u16::to_le_bytes));
        bytes.extend(b"\0\0abc\0fine text\0");
        let (found, is_whole) = texts(&bytes);
        assert!(is_whole);
        assert_eq!(found.iter().map(|text| (text.value.as_str(), text.is_wide)).collect::<Vec<_>>(), [("across the edge", false), ("wide one", true), ("fine text", false)]);
        assert_eq!(found[0].place, PART as u64 - 3);
        let wide: Vec<u8> = std::iter::repeat_n(1, PART - 6).chain("over the edge too".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(texts(&wide).0.len(), 1);
    }
}
