//! How a Windows program is built: its headers, sections, functions and resources.

use std::collections::BTreeMap;

use object::{
    LittleEndian as LE,
    pe,
    read::pe::{ExportTarget, ImageNtHeaders, ImageOptionalHeader, ImageThunkData, PeFile, ResourceDirectory, SectionTable},
};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{Report, kind};

/// What a file asks for or offers can be made up. More than this is only there to waste time.
pub const MOST: usize = 500_000;

/// A part of a program, as it lies in memory and in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Section {
    pub name: String,
    pub address: u64,
    /// In memory.
    pub size: u64,
    /// In the file.
    pub stored: u64,
    pub place: u64,
    /// 0 for all the same, 8 for perfectly even bytes, as in packed or encrypted data.
    pub evenness: f64,
    pub read: bool,
    pub write: bool,
    pub run: bool,
}

/// A function that a program asks another library for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Import {
    pub library: String,
    /// "#12" if it is only asked for by number.
    pub name: String,
    /// Where the program keeps its address.
    pub address: u64,
    /// Loaded when it is first used.
    pub is_late: bool,
}

/// A function that a library offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Export {
    pub name: String,
    pub number: u32,
    pub address: u64,
    /// "NTDLL.RtlAllocateHeap", if another library does the work.
    pub other: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Resource {
    /// "Icon"
    pub kind: String,
    pub name: String,
    pub language: u16,
    /// What is in it, by its content.
    pub content: String,
    pub size: u64,
    pub place: u64,
    pub evenness: f64,
}

/// 0 for all the same, 8 for perfectly even bytes.
pub fn evenness(data: &[u8]) -> f64 {
    let mut counts = [0u32; 256];
    data.iter().for_each(|byte| counts[usize::from(*byte)] += 1);
    let total = data.len() as f64;
    let sum: f64 = counts.iter().filter(|count| **count > 0).map(|count| f64::from(*count) / total).map(|share| -share * share.log2()).sum();
    (sum.max(0.0) * 100.0).round() / 100.0
}

pub fn sections<Pe: ImageNtHeaders>(file: &PeFile<Pe>, bytes: &[u8]) -> Vec<Section> {
    let base = file.nt_headers().optional_header().image_base();
    file.section_table().iter().take(96).map(|section| {
        let (place, stored) = section.pe_file_range();
        let flags = section.characteristics.get(LE);
        Section {
            name: String::from_utf8_lossy(section.raw_name()).chars().filter(|letter| !letter.is_control()).collect(),
            address: base.wrapping_add(section.virtual_address.get(LE).into()),
            size: section.virtual_size.get(LE).into(),
            stored: stored.into(),
            place: place.into(),
            evenness: section.pe_data(bytes).map_or(0.0, evenness),
            read: flags & pe::IMAGE_SCN_MEM_READ != 0,
            write: flags & pe::IMAGE_SCN_MEM_WRITE != 0,
            run: flags & pe::IMAGE_SCN_MEM_EXECUTE != 0,
        }
    }).collect()
}

fn words(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).chars().filter(|letter| !letter.is_control()).take(1000).collect()
}

/// Everything it asks other libraries for, as far as its table is whole. False if it is not.
pub fn imports<Pe: ImageNtHeaders>(file: &PeFile<Pe>, bytes: &[u8], all: &mut Vec<Import>) -> bool {
    now::<Pe>(file, all).is_some() & later::<Pe>(file, bytes, all).is_some()
}

fn now<Pe: ImageNtHeaders>(file: &PeFile<Pe>, all: &mut Vec<Import>) -> Option<()> {
    let (base, step) = (file.nt_headers().optional_header().image_base(), if file.nt_headers().is_type_64() { 8 } else { 4 });
    let Some(table) = file.import_table().ok()? else { return Some(()) };
    let mut libraries = table.descriptors().ok()?;
    while let Some(library) = libraries.next().ok()? {
        let name = words(table.name(library.name.get(LE)).ok()?).to_lowercase();
        let kept = library.first_thunk.get(LE);
        let mut thunks = table.thunks(library.original_first_thunk.get(LE)).or_else(|_| table.thunks(kept)).ok()?;
        let mut place = 0;
        while let Some(thunk) = thunks.next::<Pe>().ok()? {
            let function = if thunk.is_ordinal() { format!("#{}", thunk.ordinal()) } else { words(table.hint_name(thunk.address()).ok()?.1) };
            all.push(Import { library: name.clone(), name: function, address: base.wrapping_add(kept.into()).wrapping_add(place), is_late: false });
            place += step;
            if all.len() >= MOST {
                return None;
            }
        }
    }
    Some(())
}

fn later<Pe: ImageNtHeaders>(file: &PeFile<Pe>, bytes: &[u8], all: &mut Vec<Import>) -> Option<()> {
    let (base, step) = (file.nt_headers().optional_header().image_base(), if file.nt_headers().is_type_64() { 8 } else { 4 });
    let Some(table) = file.data_directories().delay_load_import_table(bytes, &file.section_table()).ok()? else { return Some(()) };
    let mut libraries = table.descriptors().ok()?;
    while let Some(library) = libraries.next().ok()? {
        // Very old programs have addresses here, and not distances.
        if library.attributes.get(LE) & 1 == 0 {
            return None;
        }
        let name = words(table.name(library.dll_name_rva.get(LE)).ok()?).to_lowercase();
        let kept = library.import_address_table_rva.get(LE);
        let mut thunks = table.thunks(library.import_name_table_rva.get(LE)).ok()?;
        let mut place = 0;
        while let Some(thunk) = thunks.next::<Pe>().ok()? {
            let function = if thunk.is_ordinal() { format!("#{}", thunk.ordinal()) } else { words(table.hint_name(thunk.address()).ok()?.1) };
            all.push(Import { library: name.clone(), name: function, address: base.wrapping_add(kept.into()).wrapping_add(place), is_late: true });
            place += step;
            if all.len() >= MOST {
                return None;
            }
        }
    }
    Some(())
}

pub fn exports<Pe: ImageNtHeaders>(file: &PeFile<Pe>) -> Option<Vec<Export>> {
    let base = file.nt_headers().optional_header().image_base();
    let Some(table) = file.export_table().ok()? else { return Some(vec![]) };
    let names: BTreeMap<u32, String> = table.name_iter().take(MOST).filter_map(|(name, index)| Some((u32::from(index), words(table.name_from_pointer(name).ok()?)))).collect();
    Some(table.addresses().iter().take(MOST).enumerate().filter(|(_, address)| address.get(LE) != 0).map(|(index, address)| {
        let index = index as u32;
        let other = match table.target_from_address(address.get(LE)) {
            Ok(ExportTarget::ForwardByName(library, name)) => Some(format!("{}.{}", words(library), words(name))),
            Ok(ExportTarget::ForwardByOrdinal(library, number)) => Some(format!("{}.#{number}", words(library))),
            _ => None,
        };
        Export { name: names.get(&index).cloned().unwrap_or_default(), number: table.ordinal_base().wrapping_add(index), address: base.wrapping_add(address.get(LE).into()), other }
    }).collect())
}

fn kind_of(id: u16) -> String {
    match id {
        1 => "Cursor", 2 => "Bitmap", 3 => "Icon", 4 => "Menu", 5 => "Dialog", 6 => "Texts", 7 => "Font folder", 8 => "Font", 9 => "Shortcut keys", 10 => "Data", 11 => "Messages",
        12 => "Cursor group", 14 => "Icon group", 16 => "Version", 17 => "Dialog include", 19 => "Plug and play", 20 => "VXD", 21 => "Moving cursor", 22 => "Moving icon", 23 => "Web page", 24 => "Manifest",
        _ => return format!("#{id}"),
    }.to_owned()
}

/// The resource and the bytes of each one.
pub fn resources<'a>(root: &ResourceDirectory<'a>, bytes: &'a [u8], sections: &SectionTable) -> Vec<(Resource, &'a [u8])> {
    let mut all = Vec::new();
    let name = |entry: &pe::ImageResourceDirectoryEntry| match entry.name_or_id().name() {
        Some(name) => name.to_string_lossy(*root).unwrap_or_default().chars().filter(|letter| !letter.is_control()).take(200).collect(),
        None => String::new(),
    };
    let id = |entry: &pe::ImageResourceDirectoryEntry| entry.name_or_id().id().unwrap_or(0);
    let Ok(top) = root.root() else { return all };
    for kind_entry in top.entries.iter().take(1000) {
        let kind = match id(kind_entry) { 0 => name(kind_entry), id => kind_of(id) };
        let Some(names) = kind_entry.data(*root).ok().and_then(|data| data.table()) else { continue };
        for name_entry in names.entries.iter().take(20_000) {
            let own = match id(name_entry) { 0 => name(name_entry), id => format!("#{id}") };
            let Some(languages) = name_entry.data(*root).ok().and_then(|data| data.table()) else { continue };
            for language in languages.entries.iter().take(100) {
                let Some(data) = language.data(*root).ok().and_then(|data| data.data()) else { continue };
                let (address, size) = (data.offset_to_data.get(LE), data.size.get(LE));
                let Some((place, longest)) = sections.iter().find_map(|section| section.pe_file_range_at(address)) else { continue };
                let Some(content) = bytes.get(place as usize..).map(|rest| &rest[..rest.len().min(size.min(longest) as usize)]) else { continue };
                // The most common kinds have no beginning of their own.
                let what = match kind.as_str() {
                    "Icon" | "Cursor" | "Icon group" | "Cursor group" | "Bitmap" | "Dialog" | "Menu" | "Texts" | "Shortcut keys" | "Messages" | "Version" => String::new(),
                    _ => kind::detect(content, "").1,
                };
                all.push((Resource { kind: kind.clone(), name: own.clone(), language: id(language), content: if what == "Unknown data" { String::new() } else { what }, size: size.into(), place: place.into(), evenness: evenness(content) }, content));
                if all.len() >= 50_000 {
                    return all;
                }
            }
        }
    }
    all
}

const PACKERS: [(&str, &str); 22] = [
    ("UPX", "UPX"), (".aspack", "ASPack"), (".adata", "ASPack"), ("ASPack", "ASPack"), (".petite", "Petite"), (".vmp", "VMProtect"), (".themida", "Themida"), (".winlice", "WinLicense"), (".enigma", "Enigma"),
    (".MPRESS", "MPRESS"), ("pec", "PECompact"), ("PEC2", "PECompact"), (".nsp", "NsPack"), ("nsp", "NsPack"), (".boom", "Boomerang"), (".yP", "Y0da"), (".y0da", "Y0da"), (".RLPack", "RLPack"), (".ccg", "CCG"),
    (".svkp", "SVKP"), (".perplex", "Perplex"), (".arch", "Armadillo"),
];

/// Tools of Microsoft leave the versions of everything they used behind.
fn compiler(major: u8, minor: u8) -> Option<String> {
    Some(match (major, minor) {
        (14, 0..=9) => "Visual Studio 2015", (14, 10..=19) => "Visual Studio 2017", (14, 20..=29) => "Visual Studio 2019", (14, 30..=49) => "Visual Studio 2022", (14, 50..) => "Visual Studio 2026",
        (12, 0) => "Visual Studio 2013", (11, 0) => "Visual Studio 2012", (10, 0) => "Visual Studio 2010", (9, 0) => "Visual Studio 2008", (8, 0) => "Visual Studio 2005", (7, _) => "Visual Studio 2003", (6, 0) => "Visual C++ 6",
        (2, 25) => "Delphi", (2, 0..=60) => "GNU linker",
        _ => return None,
    }.to_owned())
}

/// Seconds since 1970 as a day and a time.
pub fn date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    // Years begin in March here, so that the odd day comes last.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let part = (5 * day_of_year + 2) / 153;
    let (day, month) = (day_of_year - (153 * part + 2) / 5 + 1, if part < 10 { part + 3 } else { part - 9 });
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02} {:02}:{:02} UTC", seconds % 86_400 / 3600, seconds % 3600 / 60)
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// What stands in the headers, and what is unusual about it.
pub fn headers<Pe: ImageNtHeaders>(file: &PeFile<Pe>, bytes: &[u8], report: &mut Report) {
    let headers = file.nt_headers();
    let (file_header, optional) = (headers.file_header(), headers.optional_header());
    let (table, directories) = (file.section_table(), file.data_directories());
    let base = optional.image_base();
    let mut odd = Vec::new();

    let entries: Vec<(u32, u32, u32)> = directories.get(pe::IMAGE_DIRECTORY_ENTRY_DEBUG).and_then(|directory| directory.data(bytes, &table).ok()).unwrap_or_default().chunks_exact(28).take(20)
        .filter_map(|entry| Some((long(entry, 12)?, long(entry, 24)?, long(entry, 16)?))).collect();
    let is_repeatable = entries.iter().any(|(kind, ..)| *kind == 16);
    let stamp = file_header.time_date_stamp.get(LE);
    if stamp != 0 && !is_repeatable {
        report.fact("Built", date(stamp.into()));
    }
    for (_, place, size) in entries.iter().filter(|(kind, ..)| *kind == 2) {
        let name = bytes.get(*place as usize..).map(|data| &data[..data.len().min(*size as usize)]).filter(|data| data.starts_with(b"RSDS")).and_then(|data| data.get(24..));
        if let Some(name) = name {
            report.fact("Symbols", String::from_utf8_lossy(name.split(|byte| *byte == 0).next().unwrap_or_default()));
        }
    }
    let (major, minor) = (optional.major_linker_version(), optional.minor_linker_version());
    report.fact("Linker", match compiler(major, minor) { Some(name) => format!("{major}.{minor} ({name})"), None => format!("{major}.{minor}") });
    let entry = optional.address_of_entry_point();
    if entry != 0 {
        report.fact("Entry point", format!("{:#x}", base.wrapping_add(entry.into())));
    }
    report.fact("Image base", format!("{base:#x}"));

    let flags = optional.dll_characteristics();
    let protections = [(pe::IMAGE_DLLCHARACTERISTICS_DYNAMIC_BASE, "ASLR"), (pe::IMAGE_DLLCHARACTERISTICS_HIGH_ENTROPY_VA, "64-bit ASLR"), (pe::IMAGE_DLLCHARACTERISTICS_NX_COMPAT, "DEP"), (pe::IMAGE_DLLCHARACTERISTICS_GUARD_CF, "CFG"), (pe::IMAGE_DLLCHARACTERISTICS_FORCE_INTEGRITY, "Signature needed"), (pe::IMAGE_DLLCHARACTERISTICS_APPCONTAINER, "App container")];
    report.fact("Protections", protections.iter().filter(|(flag, _)| flags & flag != 0).map(|(_, name)| *name).collect::<Vec<_>>().join(", "));
    for (flag, name) in [(pe::IMAGE_DLLCHARACTERISTICS_DYNAMIC_BASE, "No ASLR"), (pe::IMAGE_DLLCHARACTERISTICS_NX_COMPAT, "No DEP")] {
        if flags & flag == 0 {
            odd.push(name.to_owned());
        }
    }

    // The place of the certificates is the only one that counts from the start of the file.
    let signed = directories.get(pe::IMAGE_DIRECTORY_ENTRY_SECURITY).map(|directory| (directory.virtual_address.get(LE) as usize, directory.size.get(LE) as usize)).filter(|(place, _)| *place != 0);
    let end = table.iter().map(|section| { let (place, size) = section.pe_file_range(); place as usize + size as usize }).max().unwrap_or(0).min(bytes.len());
    let last = signed.map_or(bytes.len(), |(place, _)| place.min(bytes.len()));
    if let Some(rest) = bytes.get(end..last).filter(|rest| rest.iter().any(|byte| *byte != 0)) {
        let what = kind::detect(rest, "").1;
        report.fact("Behind the program", format!("{} bytes, evenness {}{}", rest.len(), evenness(rest), if what == "Unknown data" { String::new() } else { format!(", {what}") }));
    }

    let packers: Vec<&str> = report.sections.iter().flat_map(|section| PACKERS.iter().filter(|(sign, _)| section.name.starts_with(sign)).map(|(_, name)| *name)).collect();
    if let Some(packer) = packers.first() {
        report.fact("Packed with", *packer);
    }
    let packed: Vec<String> = report.sections.iter().filter(|section| section.run && section.stored > 4096 && section.evenness > 7.2).map(|section| section.name.clone()).collect();
    if !packed.is_empty() {
        report.fact("Packed code", packed.join(", "));
        report.gap("Its code is packed, so most functions and texts are hidden");
    }
    for section in &report.sections {
        if section.run && section.write {
            odd.push(format!("{} can be written and run", section.name));
        }
        if section.run && section.stored == 0 && section.size > 0 {
            odd.push(format!("{} is filled only when it runs", section.name));
        }
    }
    match table.iter().zip(&report.sections).find(|(section, _)| section.contains_rva(entry)) {
        Some((_, section)) if !section.run => odd.push("Begins outside of its code".into()),
        None if entry != 0 => odd.push("Begins outside of its sections".into()),
        _ => {}
    }
    if stamp > 0 && !is_repeatable && (stamp < 631_152_000 || std::time::UNIX_EPOCH.elapsed().is_ok_and(|now| u64::from(stamp) > now.as_secs() + 86_400)) {
        odd.push("The date is made up".into());
    }
    let sum = optional.check_sum();
    if sum != 0 && sum != checksum(bytes, (file.dos_header().nt_headers_offset() as usize) + 4 + 20 + 64) {
        odd.push("Its checksum is wrong".into());
    }
    let early = directories.get(pe::IMAGE_DIRECTORY_ENTRY_TLS).and_then(|directory| directory.data(bytes, &table).ok()).and_then(|data| if headers.is_type_64() { data.get(24..32).map(|at| u64::from_le_bytes(at.try_into().unwrap_or_default())) } else { long(data, 12).map(u64::from) }).filter(|at| *at != 0);
    if let Some(list) = early.and_then(|at| table.pe_data_at(bytes, u32::try_from(at.checked_sub(base)?).ok()?)) && list.iter().take(8).any(|byte| *byte != 0) {
        report.fact("Before it begins", "Runs code before its entry point");
    }
    report.fact("Unusual", odd.join(", "));
}

/// The sum Windows checks for drivers.
fn checksum(bytes: &[u8], skip: usize) -> u32 {
    let mut sum = 0u64;
    let (pairs, rest) = bytes.as_chunks::<2>();
    for (place, pair) in pairs.iter().enumerate() {
        if place != skip / 2 && place != skip / 2 + 1 {
            sum += u64::from(u16::from_le_bytes(*pair));
        }
    }
    sum += rest.first().map_or(0, |byte| u64::from(*byte));
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    (sum + bytes.len() as u64) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_and_evenness() {
        assert_eq!(date(0), "1970-01-01 00:00 UTC");
        assert_eq!(date(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(date(1_798_675_199), "2026-12-30 23:59 UTC");
        assert_eq!((evenness(&[7; 5000]), evenness(&(0..=255).collect::<Vec<u8>>()), evenness(&[])), (0.0, 8.0, 0.0));
    }
}
