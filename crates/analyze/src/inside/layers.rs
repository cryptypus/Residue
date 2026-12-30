//! What scripts hide: encoded texts, letters written as numbers, and words torn apart. It is undone by rules, never by running it.

use std::{borrow::Cow, io::Read, sync::LazyLock};

use regex::{Captures, Regex};

use super::{Hands, give, mail};
use crate::{Family, kind, script};

const MOST: usize = 16 << 20;
const MOST_LAYERS: usize = 500;

static BASE64: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9+/]{24,}={0,2}").expect("constant"));
static HEX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:[0-9A-Fa-f]{2}){24,}|(?:(?:0x|\\x|&H)[0-9A-Fa-f]{1,2}[\s,;_]*){16,}").expect("constant"));
static HEX_PAIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:0x|\\x|&H)([0-9A-Fa-f]{1,2})").expect("constant"));
static NUMBERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{1,3}(?:\s*[,;|]\s*\d{1,3}){15,}\b").expect("constant"));
static LETTERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\[char\]\s*\(?\s*(0x[0-9a-f]{1,4}|\d{1,5})\s*\)?|\bchrw?\$?\(\s*(&h[0-9a-f]{1,4}|\d{1,5})\s*\)").expect("constant"));
static FROM_CODES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)String\.fromCharCode\(([\s\d,xa-f]+)\)").expect("constant"));
static JOINED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"'\s*\+\s*'|"\s*[+&]\s*(?:_\s*\r?\n\s*)?"|'\s*\+\s*"|"\s*\+\s*'"#).expect("constant"));
static FORMAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)["']((?:\{\d{1,3}\}){2,})["']\s*-f\s*((?:["'][^"']*["']\s*,\s*)*["'][^"']*["'])"#).expect("constant"));
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"["']([^"']*)["']"#).expect("constant"));
static PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{(\d{1,3})\}").expect("constant"));
static ESCAPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\x([0-9A-Fa-f]{2})|\\u([0-9A-Fa-f]{4})|%u([0-9A-Fa-f]{4})|%([0-9A-Fa-f]{2})").expect("constant"));

fn number(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    match text.strip_prefix("0x").or(text.strip_prefix("&h")) {
        Some(digits) => u32::from_str_radix(digits, 16).ok(),
        None => text.parse().ok(),
    }
}

/// Text again, if it looks like some.
fn readable(bytes: &[u8]) -> Option<String> {
    let is_fine = |text: &str| {
        let (all, odd) = text.chars().fold((0, 0), |(all, odd), letter| (all + 1, odd + usize::from(letter == '\u{fffd}' || (letter.is_control() && !letter.is_whitespace()) || matches!(u32::from(letter), 0x3400..=0xffff))));
        all >= 8 && odd * 20 < all
    };
    let zeros = bytes.iter().skip(1).step_by(2).filter(|byte| **byte == 0).count();
    if bytes.len() >= 16 && zeros * 5 > bytes.len() {
        let text = String::from_utf16_lossy(&bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>());
        return is_fine(&text).then_some(text);
    }
    let text = String::from_utf8_lossy(bytes);
    is_fine(&text).then(|| text.into_owned())
}

/// Bytes worth a look: a text, or a file of a known type. Also what is packed in them without a sign of its own.
fn worth(bytes: Vec<u8>) -> Option<(Vec<u8>, bool)> {
    if let Some(text) = readable(&bytes) {
        return Some((text.into_bytes(), true));
    }
    let (family, _) = kind::detect(&bytes, "");
    if !matches!(family, Family::Other | Family::Text | Family::Script) && !bytes.starts_with(b"BM") {
        return Some((bytes, false));
    }
    // Packed, as .NET does it.
    let mut found = Vec::new();
    let skip = if bytes.first() == Some(&0x78) { 2 } else { 0 };
    let _ = flate2::read::DeflateDecoder::new(bytes.get(skip..)?).take(MOST as u64).read_to_end(&mut found);
    if found.len() > bytes.len() / 2 && found.len() > 32 {
        if let Some(text) = readable(&found) {
            return Some((text.into_bytes(), true));
        }
        if !matches!(kind::detect(&found, "").0, Family::Other) {
            return Some((found, false));
        }
    }
    // Machine code begins like this more often than anything else does.
    (bytes.starts_with(b"\xfc\xe8") || bytes.starts_with(b"\xfc\x48\x83\xe4\xf0")).then_some((bytes, false))
}

fn letter(code: Option<u32>) -> String {
    code.and_then(char::from_u32).map(String::from).unwrap_or_default()
}

/// The same script with its words put together again. Nothing if it was plain already.
fn simpler(text: &str, extension: &str) -> Option<String> {
    let mut now = Cow::Borrowed(text);
    let mut steps = 0;
    let mut change = |now: &mut Cow<str>, pattern: &Regex, with: &dyn Fn(&Captures) -> String| {
        let count = pattern.find_iter(now).count();
        if count > 0 {
            steps += count;
            *now = Cow::Owned(pattern.replace_all(now, |hit: &Captures| with(hit)).into_owned());
        }
    };
    for _ in 0..3 {
        change(&mut now, &LETTERS, &|hit| format!("'{}'", letter(number(hit.get(1).or(hit.get(2)).map_or("", |code| code.as_str())))));
        change(&mut now, &FROM_CODES, &|hit| format!("'{}'", hit[1].split(',').map(|code| letter(number(code))).collect::<String>()));
        change(&mut now, &FORMAT, &|hit| {
            let parts: Vec<&str> = QUOTED.captures_iter(hit.get(2).map_or("", |all| all.as_str())).map(|part| part.get(1).map_or("", |part| part.as_str())).collect();
            format!("'{}'", PLACE.captures_iter(&hit[1]).map(|place| place[1].parse::<usize>().ok().and_then(|place| parts.get(place).copied()).unwrap_or("")).collect::<String>())
        });
        change(&mut now, &JOINED, &|_| String::new());
    }
    if ESCAPED.find_iter(&now).count() > 8 {
        change(&mut now, &ESCAPED, &|hit| letter(hit.iter().skip(1).flatten().next().and_then(|code| u32::from_str_radix(code.as_str(), 16).ok())));
    }
    // Signs that do nothing but tear words apart.
    let noise = match extension { "ps1" | "psm1" => Some('`'), "bat" | "cmd" => Some('^'), _ => None };
    if let Some(noise) = noise {
        let count = now.matches(noise).count();
        if count > 4 {
            steps += count;
            now = Cow::Owned(now.replace(noise, ""));
        }
    }
    (steps > 3 && now != text).then(|| now.into_owned())
}

pub fn open(bytes: &[u8], extension: &str, hands: &mut dyn Hands) {
    let text = script::text(&bytes[..bytes.len().min(MOST)]);
    let mut index = 0;
    // What a script starts is mostly PowerShell, whatever it is itself.
    let ending = |text: &[u8], is_text: bool| {
        if !is_text {
            return "";
        }
        let start = String::from_utf8_lossy(&text[..text.len().min(4096)]).to_lowercase();
        if start.contains("<html") || start.contains("<script") { ".html" } else if start.contains("createobject(") || start.contains("\ndim ") { ".vbs" } else if start.contains("function(") || start.contains("var ") { ".js" } else if start.contains("@echo") { ".bat" } else if start.contains('$') || start.contains("invoke-") || start.contains("iex") { ".ps1" } else { ".txt" }
    };
    let simple = simpler(&text, extension);
    if let Some(simple) = &simple {
        give(hands, index, &format!("Put together.{extension}"), simple.as_bytes());
        index += 1;
    }
    // The simpler text holds everything the first one held.
    let text = simple.as_deref().unwrap_or(&text);
    let mut seen: Vec<(usize, usize)> = Vec::new();
    let mut lines = (0, 1);
    let mut found = Vec::new();
    for hit in BASE64.find_iter(text).take(20_000) {
        // Long paths and names fit too, and so do digits.
        if hit.as_str().bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        if let Some((own, is_text)) = mail::base64(hit.as_str().as_bytes()).and_then(worth) {
            found.push((hit.start(), hit.end(), "Base64", own, is_text));
        }
    }
    for hit in HEX.find_iter(text).take(20_000) {
        let own: Vec<u8> = if HEX_PAIR.is_match(hit.as_str()) {
            HEX_PAIR.captures_iter(hit.as_str()).filter_map(|pair| u8::from_str_radix(&pair[1], 16).ok()).collect()
        } else {
            hit.as_str().as_bytes().as_chunks::<2>().0.iter().filter_map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()).collect()
        };
        if let Some((own, is_text)) = worth(own) {
            found.push((hit.start(), hit.end(), "Hex", own, is_text));
        }
    }
    for hit in NUMBERS.find_iter(text).take(20_000) {
        let own: Option<Vec<u8>> = hit.as_str().split([',', ';', '|']).map(|part| part.trim().parse().ok()).collect();
        if let Some((own, is_text)) = own.and_then(worth) {
            found.push((hit.start(), hit.end(), "Numbers", own, is_text));
        }
    }
    found.sort_by_key(|(start, ..)| *start);
    for (start, end, how, own, is_text) in found {
        if hands.is_done() || index > MOST_LAYERS {
            return;
        }
        if seen.last().is_some_and(|(_, last)| start < *last) {
            continue;
        }
        seen.push((start, end));
        lines = (start, lines.1 + text[lines.0..start].matches('\n').count());
        give(hands, index, &format!("{how} in line {}{}", lines.1, ending(&own, is_text)), &own);
        index += 1;
    }
}

/// The arguments of a shortcut are a command, and commands can hide something too.
pub fn shortcut(bytes: &[u8], hands: &mut dyn Hands) {
    let report = crate::describe(bytes, "x.lnk", &super::Packed::No);
    let Some(arguments) = report.facts.iter().find(|fact| fact.name == "Arguments").filter(|fact| fact.value.len() > 40) else { return };
    let opens = report.facts.iter().find(|fact| fact.name == "Opens" || fact.name == "Relative path").map_or("", |fact| fact.value.as_str());
    let extension = if format!("{opens}{}", arguments.value).to_lowercase().contains("powershell") { "ps1" } else { "cmd" };
    give(hands, 0, &format!("Command.{extension}"), format!("{opens} {}", arguments.value).as_bytes());
}
