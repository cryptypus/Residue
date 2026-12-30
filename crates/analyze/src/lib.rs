//! Looks into a file without running it. Whatever a file says about itself is a claim and never an instruction.

mod archive;
pub mod code;
mod document;
mod dotnet;
pub mod extract;
pub mod inside;
mod java;
mod kind;
mod managed;
pub mod memory;
mod mentions;
mod msi_file;
mod program;
mod script;
mod shortcut;
mod structure;
pub mod texts;
pub mod uninstaller;

use std::{fs::File, io::{self, Read}, path::Path, time::{Duration, Instant}};

use serde::{Deserialize, Serialize};
use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use ts_rs::TS;

use inside::{Inner, Packed};
use mentions::Found;

pub use extract::{Clue, ClueKind};
pub use kind::Family;
pub use program::functions_of;
pub use structure::{Export, Import, Resource, Section, evenness};

/// The address that a piece of memory lay at.
pub const FROM_MEMORY: &str = "Address in memory";

/// Unpacking may take this long. What was not reached by then is said.
const MOST_TIME: Duration = Duration::from_secs(45);
/// Larger parts of a document are pictures and films, and not words.
const MOST_WORDS: usize = 32 << 20;
const MOST_CLUES: usize = 1000;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub sha1: String,
    pub md5: String,
    pub family: Family,
    /// "Windows program, 64-bit"
    pub kind: String,
    pub facts: Vec<Fact>,
    /// What the file is able to do, as far as it says so itself.
    pub abilities: Vec<Ability>,
    /// Text found in the file. It proves nothing about what is really used.
    pub mentions: Mentions,
    /// What it gives away about whoever made it. Also from the files inside.
    #[serde(default)]
    pub clues: Vec<Clue>,
    /// Everything inside, however deep.
    pub contents: Vec<Entry>,
    /// Registry keys, services and shortcuts that an installer creates.
    pub installs: Vec<Fact>,
    /// Only programs have these four.
    pub sections: Vec<Section>,
    pub imports: Vec<Import>,
    pub exports: Vec<Export>,
    pub resources: Vec<Resource>,
    /// What could not be looked at, and why. Silence would look like "nothing there".
    pub gaps: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Fact {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Ability {
    pub title: String,
    /// The functions or words it was read from.
    pub because: Vec<String>,
}

/// A file inside the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub family: Family,
    /// Empty if it could not be opened.
    pub kind: String,
    pub sha256: String,
    /// How to find it again: its number in each file it is in.
    pub at: Vec<u32>,
    /// Why it could not be opened.
    pub gap: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Mentions {
    pub urls: Vec<String>,
    pub addresses: Vec<String>,
    pub keys: Vec<String>,
    pub paths: Vec<String>,
}

impl Report {
    pub(crate) fn fact(&mut self, name: &str, value: impl Into<String>) {
        let value: String = value.into().chars().filter(|letter| !letter.is_control()).take(20_000).collect();
        if !value.trim().is_empty() && self.facts.len() < 60 {
            self.facts.push(Fact { name: name.to_owned(), value: value.trim().to_owned() });
        }
    }

    pub(crate) fn gap(&mut self, text: &str) {
        if !self.gaps.iter().any(|gap| gap == text) {
            self.gaps.push(text.to_owned());
        }
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn file(path: &Path) -> io::Result<Report> {
    Ok(bytes_named(&std::fs::read(path)?, &path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()))
}

/// The same for bytes in memory. Never panics, whatever they are.
pub fn bytes_named(bytes: &[u8], name: &str) -> Report {
    look(bytes, name, &mut |_| {})
}

/// The same, and everything inside is shown to somebody else too.
pub fn look(bytes: &[u8], name: &str, visit: &mut dyn FnMut(&Inner)) -> Report {
    let packed = Packed::read(bytes);
    let (((sha256, sha1), md5), (mut report, mut found)) = rayon::join(
        || rayon::join(|| rayon::join(|| hex(&Sha256::digest(bytes)), || hex(&Sha1::digest(bytes))), || hex(&Md5::digest(bytes))),
        || rayon::join(|| describe(bytes, name, &packed), || { let mut found = Found::default(); found.look(bytes, true); found }),
    );
    (report.sha256, report.sha1, report.md5) = (sha256, sha1, md5);
    // What a script or a document hides belongs to it. The files of an archive speak for themselves.
    let is_one = matches!(report.family, Family::Script | Family::Document | Family::Shortcut | Family::Text);
    if bytes.starts_with(b"%PDF") {
        let (plain, is_whole) = inside::plain_pdf(bytes);
        document::pdf(&plain, &mut report);
        found.look(&plain, true);
        if !is_whole {
            report.gap("Parts of the document could not be unpacked");
        }
    }
    let mut contents = Vec::new();
    let mut classes = Vec::new();
    let mut clues: std::collections::BTreeSet<Clue> = extract::clues(bytes, name).into_iter().collect();
    let gaps = inside::walk(bytes, name, &packed, Instant::now() + MOST_TIME, &mut |inner| {
        let mut entry = Entry { name: inner.name.to_owned(), size: inner.size, family: Family::Other, kind: String::new(), sha256: String::new(), at: inner.path.to_vec(), gap: None };
        match inner.bytes {
            Ok(own) => {
                (entry.family, entry.kind) = kind::detect(own, &inside::extension(inner.name));
                entry.sha256 = hex(&Sha256::digest(own));
                if is_one && own.len() < MOST_WORDS {
                    if entry.family == Family::Script {
                        script::able(&script::text(own), &mut report);
                    }
                    found.look(own, true);
                }
                if own.len() < MOST_WORDS && clues.len() < MOST_CLUES {
                    clues.extend(extract::clues(own, inner.name));
                }
                if let Some(class) = java::Class::read(own) {
                    classes.extend(class.uses());
                }
            }
            Err(ref why) => entry.gap = Some(why.clone()),
        }
        visit(&inner);
        contents.push(entry);
    });
    gaps.iter().for_each(|gap| report.gap(gap));
    if !classes.is_empty() {
        program::able(&classes, &mut report);
    }
    if report.family == Family::Archive {
        report.fact("Files inside", contents.iter().filter(|entry| entry.at.len() == 1).count().to_string());
    }
    let can_run = contents.iter().filter(|entry| matches!(entry.family, Family::Program | Family::Installer | Family::Script | Family::Shortcut) || kind::can_run(&entry.name)).count();
    if can_run > 0 && !is_one {
        report.fact("Programs and scripts inside", can_run.to_string());
    }
    let locked = contents.iter().filter(|entry| entry.gap.is_some()).count();
    if locked > 0 {
        report.gap(&format!("{locked} files inside could not be opened"));
    }
    report.contents = contents;
    report.clues = clues.into_iter().collect();
    report.mentions = found.into_mentions();
    report
}

/// Addresses, keys and paths anywhere in it.
pub fn mentions(bytes: &[u8]) -> Mentions {
    let mut found = Found::default();
    found.look(bytes, true);
    found.into_mentions()
}

/// The words of a text file, however they are stored.
pub fn text_of(bytes: &[u8]) -> String {
    script::text(bytes)
}

/// The file that a shortcut opens, if it says so.
pub fn opened_by(shortcut: &Path) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(shortcut).ok()?.take(1024 * 1024).read_to_end(&mut bytes).ok()?;
    let report = describe(&bytes, "x.lnk", &Packed::No);
    report.facts.into_iter().find(|fact| report.family == Family::Shortcut && fact.name == "Opens").map(|fact| fact.value)
}

pub(crate) fn describe(bytes: &[u8], name: &str, packed: &Packed) -> Report {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase()).unwrap_or_default();
    let from_memory = memory::piece(name);
    let (family, title) = match from_memory {
        Some((memory::Piece::Code { is_64 }, _)) => (Family::Program, format!("Code from memory, {}-bit", if is_64 { 64 } else { 32 })),
        _ => kind::detect(bytes, &extension),
    };
    let mut report = Report { name: name.to_owned(), size: bytes.len() as u64, family, kind: title, ..Report::default() };
    if let Some(expected) = kind::disguise(family, &extension) {
        report.fact("Name", format!("Ends with .{extension}, but it is {expected}"));
    }
    if let Some((_, address)) = from_memory {
        report.fact(FROM_MEMORY, format!("{address:#x}"));
    }
    match family {
        Family::Program if matches!(from_memory, Some((memory::Piece::Code { .. }, _))) => {}
        Family::Program => program::look(bytes, packed, &mut report),
        Family::Installer => msi_file::look(bytes, &mut report),
        Family::Script => script::look(bytes, &extension, &mut report),
        Family::Shortcut => shortcut::look(bytes, &mut report),
        Family::Archive => archive::look(bytes, &mut report),
        Family::Document => document::look(bytes, &mut report),
        Family::Other if let Some(class) = java::Class::read(bytes) => {
            report.fact("Class", class.name.clone());
            report.fact("Needs Java", class.version.saturating_sub(44).to_string());
            report.imports = class.uses();
            let imports = std::mem::take(&mut report.imports);
            program::able(&imports, &mut report);
            report.imports = imports;
        }
        Family::Other if let Some(version) = inside::python::version(bytes) => report.fact("Needs Python", version),
        Family::Picture | Family::Media | Family::Text | Family::Other => {}
    }
    report
}
