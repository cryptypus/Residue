//! Finds addresses, registry keys and paths in the text of a file, in both ways Windows writes text.

use std::{collections::BTreeSet, net::Ipv4Addr, sync::LazyLock};

use rayon::prelude::*;
use regex::bytes::Regex;

use crate::Mentions;

/// Longer than everything that is searched for, written with two bytes for a letter.
pub const OVERLAP: usize = 64 * 1024;
const PART: usize = 8 * 1024 * 1024;

fn regex(text: &str) -> Regex {
    Regex::new(text).expect("the patterns are constants and tested")
}

// Rust and Go keep their texts without anything in between, so a word may end right before these.
static URL: LazyLock<Regex> = LazyLock::new(|| regex(r#"(?i-u)(?:https?|\bwss?|s?ftp)://[a-z0-9][a-z0-9.\-]{0,250}[a-z0-9](?::[0-9]{1,5})?(?:/[a-z0-9\-._~:/?#\[\]@!$&()*+,;=%]*)?"#));
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| regex(r"(?-u)\b[0-9]{1,3}(?:\.[0-9]{1,3}){3}\b"));
static KEY: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)(?:HKEY_[A-Z_]{4,20}|HKLM|HKCU|HKCR|\bSOFTWARE|\bSYSTEM\\CurrentControlSet)\\[a-z0-9 _.\-{}\\]{3,260}"));
static PATH: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)(?:\b[a-z]:\\|%[a-z()0-9_]{3,30}%\\)[a-z0-9 _.\-()%\\]{3,260}"));

/// Addresses that every program carries because of its certificates and file formats. They come last.
const EVERYWHERE: [&str; 12] = [
    "schemas.microsoft.com", "www.w3.org", "schemas.openxmlformats.org", "ocsp.", "crl.", "crl3.", "crl4.", "cacerts.", "www.digicert.com", "purl.org", "ns.adobe.com", "www.microsoft.com/pki",
];

#[derive(Default)]
pub struct Found([BTreeSet<String>; 4]);

impl Found {
    /// Looks at one piece of a file. `is_last` is false if the next piece begins with the end of this one.
    pub fn look(&mut self, bytes: &[u8], is_last: bool) {
        let parts: Vec<(usize, usize)> = (0..bytes.len()).step_by(PART).map(|start| (start, (start + PART + OVERLAP).min(bytes.len()))).collect();
        let all = parts.into_par_iter().map(|(start, end)| {
            let part = &bytes[start..end];
            // Something that ends exactly where the part ends may go on. The next part has it whole.
            let is_cut = !(end == bytes.len() && is_last);
            let mut found = Self::default();
            let end = [part.len()];
            search(part, if is_cut { &end } else { &[] }, &mut found.0);
            let (text, ends) = narrow(part);
            search(&text, if is_cut { &ends } else { &[] }, &mut found.0);
            found
        });
        let found = all.reduce(Self::default, |mut one, mut other| {
            one.0.iter_mut().zip(&mut other.0).for_each(|(one, other)| one.append(other));
            one
        });
        self.0.iter_mut().zip(found.0).for_each(|(all, mut new)| all.append(&mut new));
    }

    pub fn into_mentions(self) -> Mentions {
        let [mut urls, addresses, keys, paths] = self.0.map(|set| set.into_iter().collect::<Vec<String>>());
        urls.sort_by_key(|url| {
            let host = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
            EVERYWHERE.iter().any(|common| host.starts_with(common))
        });
        Mentions { urls, addresses, keys, paths }
    }
}

/// Windows writes most text with a zero after every letter. This keeps only such text, with a line break between pieces.
/// Also says where the text stops only because the bytes do.
pub(crate) fn narrow(bytes: &[u8]) -> (Vec<u8>, [usize; 2]) {
    let mut text = Vec::new();
    let mut ends = [0; 2];
    for start in [0, 1] {
        let mut length = 0;
        for pair in bytes.get(start..).unwrap_or_default().as_chunks::<2>().0 {
            if pair[1] == 0 && (32..127).contains(&pair[0]) {
                text.push(pair[0]);
                length += 1;
            } else if length > 0 {
                if length < 6 {
                    text.truncate(text.len() - length);
                } else {
                    text.push(b'\n');
                }
                length = 0;
            }
        }
        ends[start] = text.len();
        text.push(b'\n');
    }
    (text, ends)
}

fn search(text: &[u8], cuts: &[usize], found: &mut [BTreeSet<String>; 4]) {
    let [urls, addresses, keys, paths] = found;
    let take = |pattern: &Regex, set: &mut BTreeSet<String>, good: fn(&str) -> bool| {
        for hit in pattern.find_iter(text) {
            if cuts.contains(&hit.end()) {
                continue;
            }
            let hit = String::from_utf8_lossy(hit.as_bytes());
            let hit = hit.trim_end_matches(['.', ',', ';', ')', ' ', '\\', '\'', '"']);
            if good(hit) {
                set.insert(hit.to_owned());
            }
        }
    };
    take(&URL, urls, |url| {
        let host = url.split_once("://").map_or(url, |(_, rest)| rest);
        host.contains('.')
    });
    take(&ADDRESS, addresses, |text| {
        // Four numbers with dots are usually a version, such as 6.0.0.0.
        text.parse::<Ipv4Addr>().is_ok_and(|ip| {
            let [first, second, third, fourth] = ip.octets();
            first > 9 && !(second == 0 && third == 0 && fourth == 0) && first < 224
        }) || text == "8.8.8.8" || text == "1.1.1.1" || text == "127.0.0.1"
    });
    take(&KEY, keys, |key| key.contains('\\') && key.len() > 12);
    take(&PATH, paths, |path| path.len() > 6);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_texts_that_touch_others() {
        let mut found = Found::default();
        found.look(br"busycallsuninstallhttps://residue.example/sample is hereRSTest_HKCU\Software\Fern", true);
        let mentions = found.into_mentions();
        assert_eq!(mentions.urls, ["https://residue.example/sample"]);
        assert_eq!(mentions.keys, [r"HKCU\Software\Fern"]);
    }
}
