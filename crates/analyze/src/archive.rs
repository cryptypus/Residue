//! ZIP files and everything that is secretly one. Nothing is ever written to disk.

use std::io::{Cursor, Read};

use zip::ZipArchive;

use crate::{Family, Report};

/// A tiny file can claim to unpack to terabytes. No more than this is ever unpacked from one entry.
const MOST_UNPACKED: u64 = 4 * 1024 * 1024;

pub fn open(bytes: &[u8]) -> Option<ZipArchive<Cursor<&[u8]>>> {
    ZipArchive::new(Cursor::new(bytes)).ok()
}

pub fn kind_of_zip(bytes: &[u8]) -> (Family, &'static str) {
    // These begin with a file that only says what they are.
    let start = String::from_utf8_lossy(bytes.get(30..120).unwrap_or_default());
    if let Some(kind) = start.strip_prefix("mimetypeapplication/") {
        for (name, title) in [("vnd.oasis.opendocument.text", "Text document (OpenDocument)"), ("vnd.oasis.opendocument.spreadsheet", "Spreadsheet (OpenDocument)"), ("vnd.oasis.opendocument.presentation", "Presentation (OpenDocument)"), ("epub", "E-book")] {
            if kind.starts_with(name) {
                return (Family::Document, title);
            }
        }
    }
    let Some(archive) = open(bytes) else { return (Family::Archive, "ZIP archive") };
    let has = |name: &str| archive.file_names().flatten().any(|entry| entry.starts_with(name));
    if has("[Content_Types].xml") {
        if has("word/") {
            return (Family::Document, "Word document");
        }
        if has("xl/") {
            return (Family::Document, "Excel workbook");
        }
        if has("ppt/") {
            return (Family::Document, "PowerPoint presentation");
        }
        if has("AppxManifest.xml") {
            return (Family::Archive, "Store app package");
        }
    }
    if has("META-INF/MANIFEST.MF") {
        return (Family::Archive, if has("AndroidManifest.xml") { "Android app" } else { "Java archive" });
    }
    if has("AndroidManifest.xml") {
        return (Family::Archive, "Android app");
    }
    (Family::Archive, "ZIP archive")
}

pub fn look(bytes: &[u8], report: &mut Report) {
    let manifest = bytes.starts_with(b"PK").then(|| open(bytes)).flatten().and_then(|mut archive| read(&mut archive, "META-INF/MANIFEST.MF")).unwrap_or_default();
    if let Some(class) = String::from_utf8_lossy(&manifest).lines().find_map(|line| line.strip_prefix("Main-Class:")) {
        report.fact("Starts with", class.trim());
    }
}

/// Unpacks one small entry into memory.
pub fn read(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let mut found = Vec::new();
    archive.by_name(name).ok()?.take(MOST_UNPACKED).read_to_end(&mut found).ok()?;
    Some(found)
}
