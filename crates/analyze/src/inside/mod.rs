//! What is inside a file: archives, installers, disk images, documents and the hidden layers of scripts.
//! Everything stays in memory. Nothing is written to disk and nothing is run.

mod archives;
mod asar;
mod cab;
mod disc;
mod documents;
mod installers;
mod layers;
mod mail;
mod pdf;
pub(crate) mod python;

pub(crate) use asar::is_asar;
pub(crate) use disc::is_disc;
pub(crate) use documents::{has_macro_sheet, macros};
pub(crate) use installers::{Packed, actions};
pub(crate) use mail::is_mail;
pub(crate) use pdf::plain as plain_pdf;

use std::{io::{self, Read}, sync::OnceLock, time::Instant};

use crate::{Family, kind};

/// One file that unpacks to more than this is left closed.
pub const MOST_ONE: u64 = 512 << 20;
/// All together, however deep they are.
const MOST_ALL: u64 = 3 << 30;
const MOST_FILES: usize = 100_000;
pub const DEEPEST: usize = 8;

/// Samples are passed around with this password. It is no secret.
const USUAL: &str = "infected";
static OWN: OnceLock<String> = OnceLock::new();

/// Everything that is locked opens with this one from now on. Only once in a process: a reader looks at one file.
pub fn unlock_with(password: String) {
    let _ = OWN.set(password);
}

fn password() -> &'static str {
    OWN.get().map_or(USUAL, String::as_str)
}

pub type Unpacked<'a> = Result<&'a [u8], String>;

/// Gets every file that is found inside. The order is always the same, so a number finds the same file again.
pub trait Hands {
    /// Whether to unpack this one.
    fn wants(&mut self, index: usize, name: &str, size: Option<u64>) -> bool;
    /// What it wanted.
    fn take(&mut self, index: usize, bytes: Unpacked);
    /// Something was left out.
    fn gap(&mut self, text: &str);
    fn is_done(&self) -> bool;
}

/// Everything from here, up to the limit. False if the end of it is missing.
fn all_of(from: impl Read) -> Result<(Vec<u8>, bool), String> {
    let mut bytes = Vec::new();
    match from.take(MOST_ONE + 1).read_to_end(&mut bytes) {
        Ok(_) if bytes.len() as u64 > MOST_ONE => Err("Unpacks to more than 512 MB".to_owned()),
        Ok(_) => Ok((bytes, true)),
        Err(error) if error.kind() == io::ErrorKind::OutOfMemory => Err("Needs too much memory".to_owned()),
        // Damaged at the end: what came before is still worth a look.
        Err(_) if bytes.len() > 4096 => Ok((bytes, false)),
        Err(error) => Err(plain(&error)),
    }
}

/// Hands over what `all_of` has read.
fn give_all(hands: &mut dyn Hands, index: usize, found: Result<(Vec<u8>, bool), String>) {
    if let Ok((_, false)) = found {
        hands.gap("The end of some files inside is damaged");
    }
    hands.take(index, found.as_ref().map(|(bytes, _)| bytes.as_slice()).map_err(Clone::clone));
}

fn plain(error: &impl ToString) -> String {
    error.to_string().chars().filter(|letter| !letter.is_control()).take(200).collect()
}

/// For files whose bytes are at hand already.
fn give(hands: &mut dyn Hands, index: usize, name: &str, bytes: &[u8]) {
    if hands.wants(index, name, Some(bytes.len() as u64)) {
        hands.take(index, Ok(bytes));
    }
}

pub(crate) fn extension(name: &str) -> String {
    name.rsplit(['/', '\\']).next().and_then(|name| name.rsplit_once('.')).map(|(_, end)| end.to_lowercase()).unwrap_or_default()
}

/// Opens one layer.
pub fn open(bytes: &[u8], name: &str, hands: &mut dyn Hands) {
    open_as(bytes, name, &Packed::read(bytes), hands);
}

fn open_as(bytes: &[u8], name: &str, packed: &Packed, hands: &mut dyn Hands) {
    let extension = extension(name);
    let (family, _) = kind::detect(bytes, &extension);
    match family {
        Family::Archive => archives::open(bytes, name, hands),
        Family::Program => installers::program(bytes, packed, hands),
        Family::Installer => installers::package(bytes, hands),
        Family::Document => documents::open(bytes, hands),
        Family::Script => layers::open(bytes, &extension, hands),
        Family::Shortcut => layers::shortcut(bytes, hands),
        Family::Text if extension == "eml" || mail::is_mail(bytes) => mail::open(bytes, hands),
        Family::Text if matches!(extension.as_str(), "html" | "htm" | "xml" | "svg" | "xhtml") => layers::open(bytes, "html", hands),
        Family::Other if python::is_compiled(bytes) => python::names(bytes, hands),
        _ => {}
    }
}

/// A file inside, with everything above it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inner<'a> {
    pub path: &'a [u32],
    pub name: &'a str,
    pub size: u64,
    /// Nothing if it was left closed.
    pub bytes: Unpacked<'a>,
}

struct Walk<'w> {
    path: Vec<u32>,
    name: String,
    left: &'w mut u64,
    files: &'w mut usize,
    until: Instant,
    gaps: &'w mut Vec<String>,
    visit: &'w mut dyn FnMut(Inner),
    size: u64,
}

impl Walk<'_> {
    fn stop(&mut self, why: &str) {
        self.gap(why);
        *self.files = MOST_FILES;
    }
}

impl Hands for Walk<'_> {
    fn wants(&mut self, index: usize, name: &str, size: Option<u64>) -> bool {
        self.name = name.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).take(1000).collect();
        self.size = size.unwrap_or(0);
        if Instant::now() > self.until {
            self.stop("Not everything inside: it took too long");
            return false;
        }
        if *self.files + 1 >= MOST_FILES {
            self.stop("Not everything inside: there are too many files");
            return false;
        }
        *self.files += 1;
        self.path.push(index as u32);
        let closed = if self.path.len() > DEEPEST {
            Some("Too deep")
        } else if self.size > MOST_ONE {
            Some("Unpacks to more than 512 MB")
        } else if self.size > *self.left {
            self.gap("Not everything inside: it unpacks to too much");
            Some("Too much in all")
        } else {
            None
        };
        if let Some(why) = closed {
            (self.visit)(Inner { path: &self.path, name: &self.name, size: self.size, bytes: Err(why.to_owned()) });
        }
        self.path.pop();
        closed.is_none()
    }

    fn take(&mut self, index: usize, bytes: Unpacked) {
        self.path.push(index as u32);
        let size = bytes.as_ref().map_or(self.size, |bytes| bytes.len() as u64);
        *self.left = self.left.saturating_sub(size);
        (self.visit)(Inner { path: &self.path, name: &self.name, size, bytes: bytes.clone() });
        if let Ok(bytes) = bytes && self.path.len() < DEEPEST {
            let mut deeper = Walk { path: self.path.clone(), name: String::new(), left: self.left, files: self.files, until: self.until, gaps: self.gaps, visit: self.visit, size: 0 };
            open(bytes, &self.name, &mut deeper);
        }
        self.path.pop();
    }

    fn gap(&mut self, text: &str) {
        let text = if self.path.is_empty() { text.to_owned() } else { format!("{text} (inside)") };
        if !self.gaps.contains(&text) && self.gaps.len() < 50 {
            self.gaps.push(text);
        }
    }

    fn is_done(&self) -> bool {
        *self.files + 1 >= MOST_FILES
    }
}

/// Visits everything inside, however deep. Returns what was left out.
pub(crate) fn walk(bytes: &[u8], name: &str, packed: &Packed, until: Instant, visit: &mut dyn FnMut(Inner)) -> Vec<String> {
    let (mut left, mut files, mut gaps) = (MOST_ALL, 0, Vec::new());
    open_as(bytes, name, packed, &mut Walk { path: vec![], name: String::new(), left: &mut left, files: &mut files, until, gaps: &mut gaps, visit, size: 0 });
    gaps
}

/// Looks for one file only.
struct Find {
    index: usize,
    name: String,
    found: Option<Result<Vec<u8>, String>>,
}

impl Hands for Find {
    fn wants(&mut self, index: usize, name: &str, _: Option<u64>) -> bool {
        let is_it = index == self.index && self.found.is_none();
        if is_it {
            name.clone_into(&mut self.name);
        }
        is_it
    }
    fn take(&mut self, _: usize, bytes: Unpacked) {
        self.found = Some(bytes.map(<[u8]>::to_vec));
    }
    fn gap(&mut self, _: &str) {}
    fn is_done(&self) -> bool {
        self.found.is_some()
    }
}

/// The file at this path, and its name.
pub fn find(bytes: &[u8], name: &str, path: &[u32]) -> io::Result<(Vec<u8>, String)> {
    let mut now: Option<Vec<u8>> = None;
    let mut name = name.to_owned();
    for index in path.iter().take(DEEPEST) {
        let mut hands = Find { index: *index as usize, name: String::new(), found: None };
        open(now.as_deref().unwrap_or(bytes), &name, &mut hands);
        now = Some(hands.found.ok_or_else(|| io::Error::other("It is not inside any more"))?.map_err(io::Error::other)?);
        name = hands.name;
    }
    Ok((now.unwrap_or_else(|| bytes.to_vec()), name))
}
