//! What installers carry and what they do: NSIS, Inno Setup, Windows Installer, and programs with something behind them.

use std::{collections::HashMap, io::{Cursor, Read}};

use innospect::InnoInstaller;
use nsis::{NsisInstaller, installer::{ExecCommand, RegistryOp}};
use object::{LittleEndian as LE, Object, ObjectSection, pe, read::pe::{ImageNtHeaders, ImageOptionalHeader, PeFile, PeFile32, PeFile64}};

use super::{Hands, MOST_ONE, archives, cab::Cabinet, give, plain, python};
use crate::{Fact, Family, dotnet, kind, structure};

fn nsis(bytes: &[u8]) -> Option<NsisInstaller<'_>> {
    // Its mark lies at the start of a block of 512 bytes. Looking for it first is much faster than reading on.
    let has_mark = bytes.chunks(512).any(|block| block.get(4..20).is_some_and(|mark| mark == b"\xef\xbe\xad\xdeNullsoftInst" || mark == b"\xed\xbe\xad\xdeNullsoftInst" || mark == b"\xef\xbe\xad\xdensisinstall\0"));
    has_mark.then(|| NsisInstaller::builder(bytes).max_decompressed_size(1 << 30).parse().ok()).flatten()
}

fn inno(bytes: &[u8]) -> Option<InnoInstaller<'_>> {
    let start = &bytes[..bytes.len().min(32 << 20)];
    let has_mark = [b"Inno Setup".as_slice(), b"rDlPtS", b"I\0n\0n\0o\0 \0S\0e\0t\0u\0p\0"].iter().any(|mark| start.windows(mark.len()).any(|part| part == *mark));
    has_mark.then(|| InnoInstaller::from_bytes_with_passwords(bytes, &[super::password(), "infected"]).or_else(|_| InnoInstaller::from_bytes(bytes)).ok()).flatten()
}

/// What a program carries, if it is an installer or has a script in it. Reading it can mean to unpack all of it, so it is done once.
pub enum Packed<'a> {
    Nsis(Box<NsisInstaller<'a>>),
    Inno(Box<InnoInstaller<'a>>),
    Python,
    Bundle,
    No,
}

impl<'a> Packed<'a> {
    pub fn read(bytes: &'a [u8]) -> Self {
        if !bytes.starts_with(b"MZ") {
            Self::No
        } else if let Some(installer) = nsis(bytes) {
            Self::Nsis(Box::new(installer))
        } else if let Some(installer) = inno(bytes) {
            Self::Inno(Box::new(installer))
        } else if python::package(bytes).is_some() {
            Self::Python
        } else if section_names(bytes).iter().any(|name| name == ".wixburn") {
            Self::Bundle
        } else {
            Self::No
        }
    }

    pub fn maker(&self) -> Option<String> {
        match self {
            Self::Nsis(installer) => Some(installer.version().to_string()),
            Self::Inno(installer) => Some(format!("Inno Setup {}", installer.version())),
            Self::Python => Some("PyInstaller".to_owned()),
            Self::Bundle => Some("WiX bundle".to_owned()),
            Self::No => None,
        }
    }
}

fn section_names(bytes: &[u8]) -> Vec<String> {
    object::File::parse(bytes).map(|file| file.sections().filter_map(|section| section.name().ok().map(str::to_owned)).collect()).unwrap_or_default()
}

/// What an installer does besides unpacking files.
pub fn actions(packed: &Packed) -> Vec<Fact> {
    let mut all = Vec::new();
    let mut add = |name: &str, value: String| {
        let value: String = value.chars().filter(|letter| !letter.is_control()).take(1000).collect();
        if all.len() < 5000 && !value.trim().is_empty() && !all.iter().any(|fact: &Fact| fact.name == name && fact.value == value) {
            all.push(Fact { name: name.to_owned(), value });
        }
    };
    let short = |root: &str| match root {
        "HKEY_LOCAL_MACHINE" => "HKLM".to_owned(),
        "HKEY_CURRENT_USER" => "HKCU".to_owned(),
        "HKEY_CLASSES_ROOT" => "HKCR".to_owned(),
        "HKEY_USERS" => "HKU".to_owned(),
        other => other.to_owned(),
    };
    if let Packed::Nsis(installer) = packed {
        let text = |text: Result<nsis::strings::NsisString, nsis::Error>| text.map(|text| text.to_string()).unwrap_or_default();
        for command in installer.exec_commands().take(5000).flatten() {
            add("Runs", match &command {
                ExecCommand::Exec(command) => text(command.command_line()),
                ExecCommand::ShellExec(command) => format!("{} {}", text(command.file()), text(command.params())),
            });
        }
        for change in installer.registry_ops().take(20_000).flatten() {
            match &change {
                RegistryOp::Write(change) => add("Registry", format!(r"{}\{}  [{}] = {}", short(change.root_name()), text(change.key()), text(change.value_name()), text(change.data()))),
                RegistryOp::Delete(change) => add("Deletes from registry", format!(r"{}\{}  {}", short(change.root_name()), text(change.key()), text(change.value_name()))),
                RegistryOp::Read(_) => {}
            }
        }
        for shortcut in installer.shortcuts().take(1000).flatten() {
            add("Shortcut", format!("{} → {} {}", text(shortcut.link_path()), text(shortcut.target()), text(shortcut.parameters())));
        }
    } else if let Packed::Inno(installer) = packed {
        for command in installer.exec_commands() {
            add("Runs", format!("{} {}", command.filename(), command.parameters()));
        }
        for change in installer.registry_ops() {
            let entry = change.source;
            add("Registry", format!(r"{:?}\{}  [{}] = {}", entry.hive, entry.subkey, entry.value_name, entry.value_text()));
        }
        for shortcut in installer.shortcuts() {
            add("Shortcut", format!("{} → {} {}", shortcut.icon.name, shortcut.icon.filename, shortcut.icon.parameters));
        }
    }
    all
}

/// The part behind the last section, without the signature.
pub fn overlay<P: ImageNtHeaders>(file: &PeFile<P>, bytes: &[u8]) -> Option<(usize, usize)> {
    let start = file.section_table().iter().map(|section| u64::from(section.pointer_to_raw_data.get(LE)) + u64::from(section.size_of_raw_data.get(LE))).max().unwrap_or(0) as usize;
    let signature = file.data_directories().get(pe::IMAGE_DIRECTORY_ENTRY_SECURITY).map_or(0, |entry| entry.virtual_address.get(LE) as usize);
    let end = if signature >= start && signature > 0 { signature.min(bytes.len()) } else { bytes.len() };
    let _ = file.nt_headers().optional_header().magic();
    (end > start + 16 && start > 0).then_some((start, end))
}

pub fn program(bytes: &[u8], packed: &Packed, hands: &mut dyn Hands) {
    match packed {
        Packed::Nsis(installer) => return nsis_files(installer, hands),
        Packed::Inno(installer) => return inno_files(installer, hands),
        Packed::Python => return python::open(bytes, hands),
        Packed::Bundle | Packed::No => {}
    }
    if let Ok(file) = PeFile64::parse(bytes) {
        parts(&file, bytes, hands);
    } else if let Ok(file) = PeFile32::parse(bytes) {
        parts(&file, bytes, hands);
    }
}

fn nsis_files(installer: &NsisInstaller, hands: &mut dyn Hands) {
    for (index, file) in installer.files().enumerate() {
        if hands.is_done() {
            return;
        }
        let Ok(file) = file else {
            hands.gap("Some files of the installer are damaged");
            continue;
        };
        let name = file.dest_path().or_else(|_| file.name()).map(|name| name.to_string()).unwrap_or_default();
        if hands.wants(index, &name, None) {
            let found = file.decompress();
            hands.take(index, found.as_deref().map_err(plain));
        }
    }
}

fn inno_files(installer: &InnoInstaller, hands: &mut dyn Hands) {
    for (index, file) in installer.files().iter().enumerate() {
        if hands.is_done() {
            return;
        }
        let Some(data) = installer.file_location_for(file) else { continue };
        if hands.wants(index, &file.destination, Some(data.original_size)) {
            let found = installer.extract(file).map_err(|error| plain(&error)).and_then(super::all_of);
            super::give_all(hands, index, found);
        }
    }
    if let Some(code) = installer.compiled_code_bytes() {
        give(hands, installer.files().len(), "Compiled script", code);
    }
    if installer.uses_slice_files() {
        hands.gap("Parts of the installer in other files");
    }
}

/// Programs, scripts, archives and documents in the resources, and what lies behind the program.
fn parts<P: ImageNtHeaders>(file: &PeFile<P>, bytes: &[u8], hands: &mut dyn Hands) {
    let mut index = 0;
    if let Ok(Some(root)) = file.data_directories().resource_directory(bytes, &file.section_table()) {
        for (resource, content) in structure::resources(&root, bytes, &file.section_table()) {
            let (family, _) = kind::detect(content, "");
            // Pictures and settings are in nearly every program.
            let is_usual = matches!(resource.kind.as_str(), "Manifest" | "Version" | "Texts" | "Dialog" | "Menu" | "Messages" | "Icon" | "Icon group" | "Cursor" | "Cursor group" | "Bitmap" | "Shortcut keys" | "HTML");
            if !is_usual && matches!(family, Family::Program | Family::Installer | Family::Script | Family::Shortcut | Family::Archive | Family::Document) {
                give(hands, index, &format!("{} {}", resource.kind, resource.name), content);
            }
            index += 1;
        }
    }
    if let Some(all) = dotnet::Assembly::read(bytes) {
        for (name, content) in all.resources() {
            give(hands, index, &name, &content);
            index += 1;
        }
    }
    let Some((start, end)) = overlay(file, bytes) else { return };
    let mut behind = &bytes[start..end];
    // A program that unpacks itself has its settings in front of the archive.
    if kind::detect(behind, "").0 != Family::Archive {
        let signs: [&[u8]; 6] = [b"7z\xbc\xaf\x27\x1c", b"Rar!\x1a\x07", b"MSCF\0\0\0\0", b"PK\x03\x04", b"\x1f\x8b\x08", b"MZ\x90\0"];
        let near = &behind[..behind.len().min(1 << 20)];
        if let Some(place) = signs.iter().filter_map(|sign| near.windows(sign.len()).position(|part| part == *sign)).min() {
            behind = &behind[place..];
        }
    }
    let (family, title) = kind::detect(behind, "");
    if family == Family::Archive {
        // It has no name of its own, so its files are shown as if they were right here.
        give(hands, index, &format!("Behind the program ({title})"), behind);
    } else if zip::ZipArchive::new(Cursor::new(behind)).is_ok_and(|archive| !archive.is_empty()) {
        archives::open_zip(behind, hands, index);
    } else {
        give(hands, index, "Behind the program", behind);
    }
}

/// Windows Installer: the files with the paths they get on the PC, and the programs it runs meanwhile.
pub fn package(bytes: &[u8], hands: &mut dyn Hands) {
    let Some(content) = crate::msi_file::content(bytes) else { return hands.gap("The package is damaged") };
    let places: HashMap<&str, (usize, &str)> = content.files.iter().enumerate().map(|(index, file)| (file.key.as_str(), (index, file.path.as_str()))).collect();
    let Ok(mut package) = msi::Package::open(Cursor::new(bytes)) else { return };
    let mut next = content.files.len();
    let mut seen = std::collections::HashSet::new();
    let mut read = |name: &str| {
        let mut found = Vec::new();
        package.read_stream(name).ok()?.take(MOST_ONE).read_to_end(&mut found).ok()?;
        Some(found)
    };
    for cabinet in &content.cabinets {
        if hands.is_done() {
            return;
        }
        // Without the sign it lies next to the package.
        let Some(own) = cabinet.strip_prefix('#') else {
            hands.gap("Files in a cabinet next to the package");
            continue;
        };
        let Some(found) = read(own) else {
            hands.gap("The package is damaged");
            continue;
        };
        match Cabinet::read(&found) {
            Some(cabinet) => cabinet.each(hands, |index, key| places.get(key).map_or_else(|| (next + index, key.to_owned()), |(index, path)| { seen.insert(*index); (*index, (*path).to_owned()) })),
            None => hands.gap("The package is damaged"),
        }
        next += 100_000;
    }
    for (index, file) in content.files.iter().enumerate().filter(|(index, _)| !seen.contains(index)) {
        if hands.is_done() {
            return;
        }
        if hands.wants(index, &file.path, Some(file.size)) {
            hands.take(index, Err("It is not in the package".to_owned()));
        }
    }
    for name in &content.streams {
        if hands.is_done() {
            return;
        }
        if let Some(found) = read(name) {
            give(hands, next, name, &found);
        }
        next += 1;
    }
}
