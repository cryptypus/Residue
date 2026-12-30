//! Office documents and PDF: whether they can run something, and where they lead.

use std::io::Cursor;

use regex::Regex;

use crate::{Ability, Report, archive, inside, program::contains};

pub fn look(bytes: &[u8], report: &mut Report) {
    if bytes.starts_with(b"%PDF") {
        if let Some(version) = bytes.get(5..8) {
            report.fact("Version", String::from_utf8_lossy(version));
        }
    } else if bytes.starts_with(b"PK") {
        office(bytes, report);
    } else if bytes.starts_with(&[0xd0, 0xcf]) {
        old_office(bytes, report);
    } else if bytes.starts_with(b"{\\rt") {
        ability(report, "Open embedded files", marks(bytes, &[b"\\objdata", b"\\objupdate", b"\\objautlink"]));
    }
}

fn marks(bytes: &[u8], marks: &[&[u8]]) -> Vec<String> {
    marks.iter().filter(|mark| contains(bytes, mark)).map(|mark| String::from_utf8_lossy(mark).into_owned()).collect()
}

/// A small file can unpack to more than any PC has room for.
const MOST_UNPACKED: usize = 256 * 1024 * 1024;

fn ability(report: &mut Report, title: &str, because: Vec<String>) {
    if !because.is_empty() {
        report.abilities.push(Ability { title: title.to_owned(), because });
    }
}

fn office(bytes: &[u8], report: &mut Report) {
    let Some(mut archive) = archive::open(bytes) else {
        report.gap("The document is damaged");
        return;
    };
    let names: Vec<String> = archive.file_names().flatten().map(std::borrow::Cow::into_owned).collect();
    let with = |part: &str| names.iter().filter(|name| name.contains(part)).cloned().collect::<Vec<_>>();
    ability(report, "Run macros", names.iter().filter(|name| name.contains("vbaProject.bin") || name.starts_with("Basic/") || name.starts_with("Scripts/")).filter(|name| !name.ends_with('/') && !name.ends_with("-lc.xml") && !name.ends_with("-lb.xml")).cloned().collect());
    ability(report, "Open embedded files", with("/embeddings/"));
    ability(report, "Run add-ons", with("/activeX/"));
    ability(report, "Run macros of an old kind", with("/macrosheets/"));
    let link = Regex::new(r#"Target="([^"]{1,500})"[^>]*TargetMode="External""#).expect("constant");
    let mut links = Vec::new();
    let mut unpacked = 0;
    for name in names.iter().filter(|name| name.ends_with(".rels")) {
        if unpacked > MOST_UNPACKED {
            report.gap("Some links: it unpacks to far too much");
            break;
        }
        if let Some(text) = archive::read(&mut archive, name) {
            unpacked += text.len();
            links.extend(link.captures_iter(&String::from_utf8_lossy(&text)).map(|hit| hit[1].to_owned()));
        }
    }
    // Fields that start a program when the document opens.
    let texts = names.iter().filter(|name| name.ends_with("document.xml") || name.contains("/worksheets/") || name.contains("/externalLinks/")).take(200).filter_map(|name| archive::read(&mut archive, name));
    let fields: Vec<String> = texts.flat_map(|text: Vec<u8>| marks(&text, &[b"DDEAUTO", b"ddeLink", b" DDE "])).collect();
    ability(report, "Start programs", fields);
    links.sort();
    links.dedup();
    ability(report, "Lead to other places", links);
}

fn old_office(bytes: &[u8], report: &mut Report) {
    let Ok(file) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        report.gap("The document is damaged");
        return;
    };
    let names: Vec<String> = file.walk().filter(cfb::Entry::is_stream).map(|entry| entry.path().to_string_lossy().into_owned()).collect();
    let modules: Vec<String> = inside::macros(bytes).into_iter().map(|(name, _)| name).collect();
    let is_macro = |name: &&String| name.contains("VBA") || name.contains("Macros");
    if modules.is_empty() && names.iter().any(|name| is_macro(&name) && name.ends_with("dir")) {
        report.gap("Its macros hold no text, or it could not be read");
    }
    ability(report, "Run macros", if modules.is_empty() { names.iter().filter(is_macro).cloned().collect() } else { modules });
    ability(report, "Run macros of an old kind", inside::has_macro_sheet(bytes));
    ability(report, "Open embedded files", names.iter().filter(|name| name.contains("Ole10Native") || name.contains("ObjectPool")).cloned().collect());
    ability(report, "Start programs", marks(bytes, &[b"DDEAUTO"]));
}

/// The text of a document with everything unpacked.
pub fn pdf(bytes: &[u8], report: &mut Report) {
    let is_name = |mark: &[u8]| {
        let mut rest = bytes;
        while let Some(at) = rest.windows(mark.len()).position(|window| window == mark) {
            rest = &rest[at + mark.len()..];
            // "/AA" is one thing, and "/AAPL" another.
            if !rest.first().is_some_and(u8::is_ascii_alphanumeric) {
                return true;
            }
        }
        false
    };
    for (title, marks) in [
        ("Run JavaScript", &[b"/JavaScript".as_slice(), b"/JS"][..]), ("Do something when opened", &[b"/OpenAction", b"/AA"]), ("Start programs", &[b"/Launch"]),
        ("Carry other files", &[b"/EmbeddedFile"]), ("Send forms", &[b"/SubmitForm"]),
    ] {
        ability(report, title, marks.iter().filter(|mark| is_name(mark)).map(|mark| String::from_utf8_lossy(mark).into_owned()).collect());
    }
    if is_name(b"/Encrypt") {
        report.gap("The document is encrypted");
    }
}
