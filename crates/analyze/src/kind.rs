//! What a file is, by its content. The ending of its name is only used for plain text, which has no other sign.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Family {
    Program,
    Installer,
    Script,
    Shortcut,
    Archive,
    Document,
    Picture,
    Media,
    Text,
    #[default]
    Other,
}

const SCRIPTS: [(&str, &str); 20] = [
    ("bas", "Office macro"), ("cls", "Office macro"), ("mjs", "JavaScript"), ("cjs", "JavaScript"), ("wsc", "Windows script"), ("sct", "Windows script"),
    ("ps1", "PowerShell script"), ("psm1", "PowerShell module"), ("bat", "Command script"), ("cmd", "Command script"), ("vbs", "VBScript"), ("vbe", "VBScript"),
    ("js", "JavaScript"), ("jse", "JavaScript"), ("wsf", "Windows script"), ("hta", "HTML program"), ("py", "Python script"), ("reg", "Registry file"), ("sh", "Shell script"), ("lua", "Lua script"),
];

/// Signs at the start of a file.
const SIGNS: [(&[u8], Family, &str); 28] = [
    (b"Cr24", Family::Archive, "Browser extension"),
    (&[0xe4, 0x52, 0x5c, 0x7b, 0x8c, 0xd8, 0xa7, 0x4d], Family::Document, "OneNote notebook"),
    (b"%PDF-", Family::Document, "PDF document"),
    (b"{\\rtf", Family::Document, "Rich text document"),
    (b"\x89PNG\r\n\x1a\n", Family::Picture, "PNG picture"),
    (b"\xff\xd8\xff", Family::Picture, "JPEG picture"),
    (b"GIF8", Family::Picture, "GIF picture"),
    (b"BM", Family::Picture, "Bitmap picture"),
    (b"\0\0\x01\0", Family::Picture, "Icon"),
    (b"II*\0", Family::Picture, "TIFF picture"),
    (b"MM\0*", Family::Picture, "TIFF picture"),
    (b"ID3", Family::Media, "MP3 audio"),
    (b"OggS", Family::Media, "Ogg media"),
    (b"fLaC", Family::Media, "FLAC audio"),
    (b"\x1aE\xdf\xa3", Family::Media, "Matroska or WebM video"),
    (b"7z\xbc\xaf\x27\x1c", Family::Archive, "7-Zip archive"),
    (b"Rar!\x1a\x07", Family::Archive, "RAR archive"),
    (b"\x1f\x8b", Family::Archive, "GZip archive"),
    (b"BZh", Family::Archive, "BZip2 archive"),
    (b"\xfd7zXZ\0", Family::Archive, "XZ archive"),
    (b"\x28\xb5\x2f\xfd", Family::Archive, "Zstandard archive"),
    (b"MSCF", Family::Archive, "Cabinet archive"),
    (b"SQLite format 3\0", Family::Other, "SQLite database"),
    (b"\x7fELF", Family::Other, "Linux program"),
    (b"\xcf\xfa\xed\xfe", Family::Other, "macOS program"),
    (b"\xca\xfe\xba\xbe", Family::Other, "macOS program"),
    (b"regf", Family::Other, "Registry hive"),
    (b"\0asm", Family::Other, "WebAssembly module"),
];

pub fn detect(bytes: &[u8], extension: &str) -> (Family, String) {
    let known = |family: Family, title: &str| (family, title.to_owned());
    if bytes.is_empty() {
        return known(Family::Other, "Empty file");
    }
    if bytes.starts_with(b"MZ") {
        return known(Family::Program, "Windows program");
    }
    if bytes.starts_with(&[0x4c, 0, 0, 0, 1, 0x14, 2, 0]) {
        return known(Family::Shortcut, "Shortcut");
    }
    if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]) {
        // The same container holds installers, old Office documents and mails.
        return match extension {
            "msi" | "msp" | "mst" => known(Family::Installer, "Windows Installer package"),
            _ if crate::msi_file::is_package(bytes) => known(Family::Installer, "Windows Installer package"),
            _ => known(Family::Document, "Office document (old format)"),
        };
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let (family, title) = crate::archive::kind_of_zip(bytes);
        return known(family, title);
    }
    if bytes.len() > 12 && bytes.starts_with(b"RIFF") {
        return match &bytes[8..12] {
            b"WEBP" => known(Family::Picture, "WebP picture"),
            b"WAVE" => known(Family::Media, "WAV audio"),
            b"AVI " => known(Family::Media, "AVI video"),
            _ => known(Family::Other, "RIFF data"),
        };
    }
    if bytes.len() > 12 && &bytes[4..8] == b"ftyp" {
        return known(Family::Media, "MP4 media");
    }
    // Both begin the same, but no program for a Mac has parts for that many processors.
    if crate::java::is_class(bytes) {
        return known(Family::Other, "Java class");
    }
    if crate::inside::python::is_compiled(bytes) {
        return known(Family::Other, "Python module");
    }
    if bytes.get(257..262) == Some(b"ustar") {
        return known(Family::Archive, "TAR archive");
    }
    if crate::inside::is_disc(bytes) {
        return known(Family::Archive, "Disk image");
    }
    if crate::inside::is_asar(bytes) {
        return known(Family::Archive, "Electron app");
    }
    if let Some((_, family, title)) = SIGNS.iter().find(|(sign, ..)| bytes.starts_with(sign)) {
        return known(*family, title);
    }
    if !is_text(bytes) {
        return known(Family::Other, "Unknown data");
    }
    if let Some((_, title)) = SCRIPTS.iter().find(|(name, _)| *name == extension) {
        return known(Family::Script, title);
    }
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_lowercase();
    if start.starts_with("#!") {
        return known(Family::Script, "Shell script");
    }
    if extension == "eml" || crate::inside::is_mail(bytes) {
        return known(Family::Text, "Mail");
    }
    if start.contains("windows registry editor") {
        return known(Family::Script, "Registry file");
    }
    if start.contains("<!doctype html") || start.contains("<html") {
        return known(Family::Text, "Web page");
    }
    known(Family::Text, "Text")
}

pub fn is_text(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(8192)];
    if sample.starts_with(&[0xff, 0xfe]) || sample.starts_with(&[0xfe, 0xff]) {
        return true;
    }
    !sample.contains(&0) && sample.iter().filter(|byte| **byte < 9 || (14..32).contains(*byte)).count() * 50 < sample.len().max(1)
}

/// Whether Windows runs files with this name.
pub fn can_run(name: &str) -> bool {
    ["exe", "dll", "scr", "com", "ps1", "bat", "cmd", "vbs", "js", "lnk", "msi", "hta"].contains(&crate::inside::extension(name).as_str())
}

/// A program that calls itself a picture is worth a word.
pub fn disguise(family: Family, extension: &str) -> Option<&'static str> {
    let harmless = ["jpg", "jpeg", "png", "gif", "bmp", "txt", "pdf", "doc", "docx", "xls", "xlsx", "mp3", "mp4", "log", "csv"].contains(&extension);
    match family {
        Family::Program if harmless => Some("a program"),
        Family::Shortcut if harmless => Some("a shortcut"),
        Family::Installer if harmless => Some("an installer"),
        _ => None,
    }
}
