//! ZIP, 7-Zip, RAR, tar, cabinets, disk images and single packed files.

use std::{borrow::Cow, io::{Cursor, Read}};

use rars::{ArchiveReadOptions, ArchiveReader};
use sevenz_rust2::{ArchiveReader as SevenZip, Password};
use zip::{ZipArchive, read::ZipReadOptions};

use super::{Hands, MOST_ONE, password, all_of, give_all, asar, cab, disc, plain};

const LOCKED: &str = "Needs a password";

pub fn open(bytes: &[u8], name: &str, hands: &mut dyn Hands) {
    match bytes {
        [b'P', b'K', ..] => open_zip(bytes, hands, 0),
        // A browser extension is a ZIP file behind a signature.
        [b'C', b'r', b'2', b'4', ..] => match bytes.windows(4).take(1 << 20).position(|part| part == b"PK\x03\x04") {
            Some(place) => open_zip(&bytes[place..], hands, 0),
            None => hands.gap("The archive is damaged"),
        },
        [b'7', b'z', 0xbc, 0xaf, ..] => seven_zip(bytes, hands),
        [b'R', b'a', b'r', b'!', ..] => rar(bytes, hands),
        [b'M', b'S', b'C', b'F', ..] => cab::open(bytes, hands),
        [0x1f, 0x8b, ..] => single(bytes, name, hands, flate2::read::MultiGzDecoder::new(bytes)),
        [b'B', b'Z', b'h', ..] => single(bytes, name, hands, bzip2::read::MultiBzDecoder::new(bytes)),
        [0xfd, b'7', b'z', b'X', ..] => single(bytes, name, hands, lzma_rust2::XzReader::new_mem_limit(bytes, true, 600_000)),
        [0x28, 0xb5, 0x2f, 0xfd, ..] => match ruzstd::decoding::StreamingDecoder::new(bytes) {
            Ok(from) => single(bytes, name, hands, from),
            Err(_) => hands.gap("The archive is damaged"),
        },
        _ if disc::is_disc(bytes) => disc::open(bytes, hands),
        _ if asar::is_asar(bytes) => asar::open(bytes, hands),
        _ => tar(bytes, hands),
    }
}

/// One packed file has no list, only its own name without the ending.
fn single(packed: &[u8], name: &str, hands: &mut dyn Hands, from: impl Read) {
    let own = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let inner = match own.rsplit_once('.') {
        Some((start, end)) if ["tgz", "tbz", "tbz2", "txz", "tzst"].contains(&end.to_lowercase().as_str()) => format!("{start}.tar"),
        Some((start, _)) if !start.is_empty() => start.to_owned(),
        _ => "Contents".to_owned(),
    };
    if hands.wants(0, &inner, None) {
        let bytes = all_of(from);
        // Hundreds of times smaller than what it holds: nothing real is like that.
        if bytes.as_ref().is_ok_and(|(bytes, _)| bytes.len() > 100 << 20 && bytes.len() / 900 > packed.len()) {
            hands.gap("It unpacks to an unlikely amount of data");
        }
        give_all(hands, 0, bytes);
    }
}

/// Its files get their numbers from `first` on.
pub fn open_zip(bytes: &[u8], hands: &mut dyn Hands, first: usize) {
    let Ok(mut archive) = ZipArchive::new(Cursor::new(bytes)) else { return hands.gap("The archive is damaged") };
    for index in 0..archive.len() {
        if hands.is_done() {
            return;
        }
        let Ok((name, size, is_locked)) = archive.by_index_raw(index).map(|entry| (entry.name().map_or_else(|_| String::from_utf8_lossy(entry.name_raw()).into_owned(), Cow::into_owned), entry.size(), entry.encrypted())) else {
            hands.gap("Some files inside are damaged");
            continue;
        };
        if name.ends_with('/') || !hands.wants(first + index, &name, Some(size)) {
            continue;
        }
        let password = is_locked.then_some(password().as_bytes());
        let found = match archive.by_index_with_options(index, ZipReadOptions::new().password(password)) {
            Ok(entry) => all_of(entry),
            Err(error) => Err(plain(&error)),
        };
        // The check at the start is one byte long, so a wrong password can look right until the end.
        give_all(hands, first + index, if is_locked && !matches!(found, Ok((_, true))) { Err(LOCKED.to_owned()) } else { found });
    }
}

fn seven_zip(bytes: &[u8], hands: &mut dyn Hands) {
    let open = |password: Password| SevenZip::new_with_memory_limit(Cursor::new(bytes), password, 700_000);
    let mut reader = match open(Password::empty()).or_else(|_| open(Password::new(password()))) {
        Ok(reader) => reader,
        Err(error) => return hands.gap(&format!("The archive does not open: {}", plain(&error))),
    };
    if (0..reader.archive().files.len()).any(|index| reader.archive().is_file_encrypted(index)) && let Ok(other) = open(Password::new(password())) {
        reader = other;
    }
    reader.set_thread_count(1);
    let files: Vec<_> = reader.archive().files.iter().map(|file| (file.name().to_owned(), file.size(), file.is_directory(), file.has_stream())).collect();
    let mut order: std::collections::HashMap<String, std::collections::VecDeque<usize>> = std::collections::HashMap::new();
    for (index, (name, _, _, has_stream)) in files.iter().enumerate() {
        if *has_stream {
            order.entry(name.clone()).or_default().push_back(index);
        }
    }
    for (index, (name, _, is_folder, has_stream)) in files.iter().enumerate() {
        if !is_folder && !has_stream {
            super::give(hands, index, name, b"");
        }
    }
    let mut last = None;
    let result = reader.for_each_entries(|entry, from| {
        let Some(index) = entry.has_stream().then(|| order.get_mut(entry.name()).and_then(std::collections::VecDeque::pop_front)).flatten() else { return Ok(true) };
        if hands.wants(index, entry.name(), Some(entry.size())) {
            last = Some(index);
            let mut found = Vec::new();
            let result = from.take(MOST_ONE).read_to_end(&mut found);
            last = None;
            match result {
                Ok(_) => hands.take(index, Ok(&found)),
                Err(error) => {
                    hands.take(index, Err(plain(&error)));
                    return Err(error.into());
                }
            }
        }
        Ok(!hands.is_done())
    });
    if let Err(error) = result {
        hands.gap(&if error.to_string().to_lowercase().contains("password") { LOCKED.to_owned() } else { format!("Not everything inside: {}", plain(&error)) });
    }
}

fn rar(bytes: &[u8], hands: &mut dyn Hands) {
    let mut options = ArchiveReadOptions::default();
    let archive = ArchiveReader::read_with_options(bytes, options).or_else(|_| {
        options.password = Some(password().as_bytes());
        ArchiveReader::read_with_options(bytes, options)
    });
    let archive = match archive {
        Ok(archive) => archive,
        Err(error) => return hands.gap(&format!("The archive does not open: {}", plain(&error))),
    };
    options.password = Some(password().as_bytes());
    options.max_member_output_bytes = Some(MOST_ONE);
    options.rar50_dictionary_size_limit = Some(512 << 20);
    let files: Vec<_> = archive.members().map(|member| (String::from_utf8_lossy(&member.meta.name).into_owned(), member.meta.unpacked_size, member.meta.is_encrypted, member.meta.has_payload(), member.meta.is_split_before || member.meta.is_split_after)).collect();
    let why = |index: usize, error: String| if files[index].2 { LOCKED.to_owned() } else { error };
    let fits: Vec<usize> = files.iter().enumerate().filter(|(_, (_, size, _, has_payload, is_split))| *has_payload && !is_split && *size <= MOST_ONE).map(|(index, _)| index).collect();
    if files.iter().any(|file| file.4) {
        hands.gap("Files that go on in another part of the archive");
    }
    if archive.is_solid() {
        // Each file needs all before it, so they are unpacked once and in their order.
        options.password = Some(password().as_bytes());
        let mut all = match archive.read_members_iter(&fits, options) {
            Ok(all) => all,
            Err(error) => return hands.gap(&format!("The archive does not open: {}", plain(&error))),
        };
        for index in fits {
            let found = all.next();
            if hands.is_done() {
                return;
            }
            if hands.wants(index, &files[index].0, Some(files[index].1)) {
                hands.take(index, match &found {
                    Some(Ok((_, bytes))) => Ok(bytes),
                    Some(Err(error)) => Err(why(index, plain(error))),
                    None => Err("What came before it is damaged".to_owned()),
                });
            }
        }
        return;
    }
    for index in fits {
        if hands.is_done() {
            return;
        }
        if hands.wants(index, &files[index].0, Some(files[index].1)) {
            let found = archive.read_member_at_with_options(index, options);
            hands.take(index, match &found {
                Ok(bytes) => Ok(bytes.as_deref().unwrap_or_default()),
                Err(error) => Err(why(index, plain(error))),
            });
        }
    }
}

fn tar(bytes: &[u8], hands: &mut dyn Hands) {
    let mut archive = tar::Archive::new(bytes);
    let Ok(entries) = archive.entries() else { return hands.gap("The archive is damaged") };
    for (index, entry) in entries.enumerate() {
        if hands.is_done() {
            return;
        }
        let Ok(mut entry) = entry else { return hands.gap("The archive is damaged") };
        let name = String::from_utf8_lossy(&entry.path_bytes()).into_owned();
        if entry.header().entry_type().is_file() && hands.wants(index, &name, Some(entry.size())) {
            give_all(hands, index, all_of(&mut entry));
        }
    }
}
