//! Mails with their attachments.

use base64::{Engine, engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig}, alphabet::STANDARD};
use regex::bytes::Regex;

use super::{Hands, give};

pub fn is_mail(bytes: &[u8]) -> bool {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(16_384)]).to_lowercase();
    start.contains("\nmime-version:") && start.contains("content-type:") && (start.contains("\nfrom:") || start.starts_with("from:"))
}

/// Without line breaks, and with or without the signs at its end.
pub fn base64(bytes: &[u8]) -> Option<Vec<u8>> {
    let config = GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent).with_decode_allow_trailing_bits(true);
    let clean: Vec<u8> = bytes.iter().copied().filter(|byte| !byte.is_ascii_whitespace()).collect();
    GeneralPurpose::new(&STANDARD, config).decode(clean).ok()
}

fn quoted(bytes: &[u8]) -> Vec<u8> {
    let mut found = Vec::new();
    let mut rest = bytes;
    while let Some((first, next)) = rest.split_first() {
        rest = next;
        if *first != b'=' {
            found.push(*first);
        } else if let Some(byte) = next.get(..2).and_then(|two| std::str::from_utf8(two).ok()).and_then(|two| u8::from_str_radix(two, 16).ok()) {
            found.push(byte);
            rest = &next[2..];
        } else {
            rest = next.strip_prefix(b"\r\n").or(next.strip_prefix(b"\n")).unwrap_or(next);
        }
    }
    found
}

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    let boundary = Regex::new(r#"(?i)boundary\s*=\s*"?([^"\s;]{1,100})"#).expect("constant");
    let name = Regex::new(r#"(?i)\b(?:file)?name\s*=\s*(?:"([^"\r\n]{1,300})"|([^\s;]{1,300}))"#).expect("constant");
    let marks: Vec<Vec<u8>> = boundary.captures_iter(bytes).take(100).map(|hit| [b"--", &hit[1]].concat()).collect();
    // Every line that begins with one of the marks ends a part.
    let mut cuts = Vec::new();
    let mut at = 0;
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b"--") && marks.iter().any(|mark| line.starts_with(mark)) {
            cuts.push((at, at + line.len()));
        }
        at += line.len();
    }
    for (index, pair) in cuts.windows(2).enumerate() {
        let part = &bytes[pair[0].1..pair[1].0];
        let end = |mark: &[u8]| part.windows(mark.len()).position(|own| own == mark).map(|place| (place, place + mark.len()));
        let Some((head, body)) = end(b"\r\n\r\n").or_else(|| end(b"\n\n")) else { continue };
        let head = &part[..head];
        let kind = String::from_utf8_lossy(head).to_lowercase();
        if kind.contains("multipart/") {
            continue;
        }
        let own = name.captures(head).and_then(|hit| hit.get(1).or(hit.get(2))).map(|name| String::from_utf8_lossy(name.as_bytes()).into_owned());
        let name = own.unwrap_or_else(|| if kind.contains("text/html") { "Message.html" } else { "Message.txt" }.to_owned());
        let body = &part[body..];
        let content = if kind.contains("base64") { base64(body).unwrap_or_else(|| body.to_vec()) } else if kind.contains("quoted-printable") { quoted(body) } else { body.to_vec() };
        give(hands, index, &name, &content);
    }
}
