//! Everything of a recording in one ZIP. What came out of a hostile file is in there too, so it is locked with the usual password.

use std::{fs::{self, File}, io::{self, Write}, path::Path};

use zip::{AesMode, CompressionMethod, ZipWriter, write::SimpleFileOptions};

use crate::{Setup, recording::Recordings, report::Dossier, rulebook::Rules, sandboxed::Run, store};

/// Known to everybody who works with such files. It keeps them from being opened by accident.
pub const PASSWORD: &str = "infected";

/// Only letters that are harmless everywhere.
fn tame(name: &str) -> String {
    let name: String = name.rsplit(['\\', '/']).next().unwrap_or_default().chars().map(|letter| if letter.is_alphanumeric() || " .-_()".contains(letter) { letter } else { '_' }).collect();
    name.trim_matches([' ', '.']).chars().rev().take(100).collect::<Vec<_>>().into_iter().rev().collect()
}

pub fn pack(setup: &Setup, rules: &Rules, id: &str, to: &Path) -> io::Result<()> {
    let recordings = Recordings::new(setup);
    let folder = recordings.timeline_folder(id)?.with_file_name("");
    let all = Dossier::gather(setup, rules, id)?;
    let run: Run = store::read_json(&folder.join("run.json")).unwrap_or_default();
    let held = recordings.timeline(id).map(|timeline| timeline.held()).unwrap_or_default();
    let mut zip = ZipWriter::new(File::create(to)?);
    let options = SimpleFileOptions::default().large_file(true).compression_method(CompressionMethod::Deflated).with_aes_encryption(AesMode::Aes256, PASSWORD);
    for (name, text) in [("report.html", all.html()), ("report.json", all.json()?), ("report.stix.json", all.stix()?)] {
        zip.start_file(name, options)?;
        zip.write_all(text.as_bytes())?;
    }
    let mut files = vec![("packets.pcapng".to_owned(), folder.join("packets.pcapng"))];
    files.extend((0..run.shots.len()).map(|place| (format!("screens/{place}.png"), folder.join("screens").join(format!("{place}.png")))));
    files.extend(run.dropped.iter().enumerate().map(|(place, file)| (format!("dropped/{place} {}", tame(&file.path)), folder.join("dropped").join(format!("{place}.bin")))));
    files.extend(held.iter().enumerate().map(|(place, held)| (format!("memory/{place} {}", tame(&held.path)), Path::new(&held.path).to_owned())));
    for (name, path) in files {
        // Not every recording has all of it.
        let Ok(mut file) = File::open(&path) else { continue };
        zip.start_file(name, options)?;
        io::copy(&mut file, &mut zip)?;
    }
    zip.finish()?.sync_all()
}

/// The same, but it only gets its name when it is whole. If it does not work, nothing is left and an older file stays.
pub fn save(setup: &Setup, rules: &Rules, id: &str, to: &Path) -> io::Result<()> {
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = Path::new(&part);
    pack(setup, rules, id, part).and_then(|()| fs::rename(part, to)).inspect_err(|_| drop(fs::remove_file(part)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lead_nowhere() {
        assert_eq!((tame(r"C:\a\..\b<c>.exe"), tame("..\\.."), tame(&format!("{}.exe", "x".repeat(300))).len()), ("b_c_.exe".to_owned(), String::new(), 100));
    }
}
