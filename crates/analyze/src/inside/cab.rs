//! Cabinets. Their files lie one behind another in a few streams, so each stream is unpacked once.

use flate2::{Decompress, FlushDecompress};
use lzxd::{Lzxd, WindowSize};

use super::{Hands, MOST_ONE};

pub struct File {
    pub name: String,
    pub size: u32,
    folder: u16,
    place: u32,
}

struct Folder {
    place: usize,
    blocks: u16,
    method: u16,
}

pub struct Cabinet<'a> {
    bytes: &'a [u8],
    reserve: usize,
    folders: Vec<Folder>,
    pub files: Vec<File>,
}

fn two(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn four(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn text(bytes: &[u8], at: &mut usize) -> Option<Vec<u8>> {
    let rest = bytes.get(*at..)?;
    let length = rest.iter().take(1000).position(|byte| *byte == 0)?;
    *at += length + 1;
    Some(rest[..length].to_vec())
}

impl<'a> Cabinet<'a> {
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let (files_at, folder_count, file_count, flags) = (four(bytes, 16)? as usize, two(bytes, 26)?, two(bytes, 28)?, two(bytes, 30)?);
        let mut at = 36;
        let (mut folder_reserve, mut reserve) = (0, 0);
        if flags & 4 != 0 {
            let header = two(bytes, at)? as usize;
            folder_reserve = usize::from(*bytes.get(at + 2)?);
            reserve = usize::from(*bytes.get(at + 3)?);
            at += 4 + header;
        }
        // The names of the cabinets before and after this one.
        for _ in 0..(flags & 1) * 2 + (flags >> 1 & 1) * 2 {
            text(bytes, &mut at)?;
        }
        let mut folders = Vec::new();
        for _ in 0..folder_count {
            folders.push(Folder { place: four(bytes, at)? as usize, blocks: two(bytes, at + 4)?, method: two(bytes, at + 6)? });
            at += 8 + folder_reserve;
        }
        let mut files = Vec::new();
        at = files_at;
        for _ in 0..file_count {
            let (size, place, folder, how) = (four(bytes, at)?, four(bytes, at + 4)?, two(bytes, at + 8)?, two(bytes, at + 14)?);
            at += 16;
            let name = text(bytes, &mut at)?;
            // Names are in the language of their PC, unless they say that they are UTF-8.
            let name = if how & 0x80 != 0 { String::from_utf8_lossy(&name).into_owned() } else { name.iter().map(|byte| char::from(*byte)).collect() };
            files.push(File { name, size, folder, place });
        }
        Some(Self { bytes, reserve, folders, files })
    }

    /// Unpacks one stream, as far as it goes.
    fn stream(&self, folder: &Folder) -> (Vec<u8>, Option<String>) {
        let mut found: Vec<u8> = Vec::new();
        let mut at = folder.place;
        let mut inflate = Decompress::new(false);
        let window = match folder.method >> 8 & 0x1f {
            15 => WindowSize::KB32,
            16 => WindowSize::KB64,
            17 => WindowSize::KB128,
            18 => WindowSize::KB256,
            19 => WindowSize::KB512,
            20 => WindowSize::MB1,
            _ => WindowSize::MB2,
        };
        let mut lzx = (folder.method & 15 == 3).then(|| Lzxd::new(window));
        for _ in 0..folder.blocks {
            let block = (|| {
                let (packed, plain) = (usize::from(two(self.bytes, at + 4)?), usize::from(two(self.bytes, at + 6)?));
                let start = at + 8 + self.reserve;
                at = start + packed;
                Some((self.bytes.get(start..start + packed)?, plain))
            })();
            let Some((block, plain)) = block else { return (found, Some("The cabinet is cut off".to_owned())) };
            if found.len() as u64 > MOST_ONE * 2 {
                return (found, Some("The cabinet unpacks to too much".to_owned()));
            }
            let is_fine = match folder.method & 15 {
                0 => {
                    found.extend_from_slice(block);
                    true
                }
                1 => {
                    inflate.reset(false);
                    // The end of the last block is told as if it was stored, because this block points back into it.
                    let before = &found[found.len().saturating_sub(0x7fff)..];
                    let length = before.len() as u16;
                    let mut known = vec![0];
                    known.extend(length.to_le_bytes());
                    known.extend((!length).to_le_bytes());
                    known.extend_from_slice(before);
                    let mut scrap = Vec::with_capacity(before.len() + 16);
                    let mut out = Vec::with_capacity(plain.max(1));
                    let is_ready = before.is_empty() || inflate.decompress_vec(&known, &mut scrap, FlushDecompress::Sync).is_ok();
                    let is_fine = is_ready && block.starts_with(b"CK") && inflate.decompress_vec(&block[2..], &mut out, FlushDecompress::Finish).is_ok() && out.len() == plain;
                    found.extend_from_slice(&out);
                    is_fine
                }
                3 => match lzx.as_mut().map(|lzx| lzx.decompress_next(block, plain)) {
                    Some(Ok(out)) => {
                        found.extend_from_slice(out);
                        true
                    }
                    _ => false,
                },
                _ => return (found, Some("This cabinet is packed in a way that is not known here".to_owned())),
            };
            if !is_fine {
                return (found, Some("The cabinet is damaged".to_owned()));
            }
        }
        (found, None)
    }

    /// Tells about all files, stream by stream. `name` gives them another number and name.
    pub fn each(&self, hands: &mut dyn Hands, mut name: impl FnMut(usize, &str) -> (usize, String)) {
        for (number, folder) in self.folders.iter().enumerate() {
            let mut stream: Option<(Vec<u8>, Option<String>)> = None;
            for (index, file) in self.files.iter().enumerate().filter(|(_, file)| usize::from(file.folder) == number) {
                if hands.is_done() {
                    return;
                }
                let (index, name) = name(index, &file.name);
                if !hands.wants(index, &name, Some(file.size.into())) {
                    continue;
                }
                let (bytes, problem) = stream.get_or_insert_with(|| self.stream(folder));
                let found = bytes.get(file.place as usize..).and_then(|rest| rest.get(..file.size as usize));
                hands.take(index, found.ok_or_else(|| problem.clone().unwrap_or_else(|| "The cabinet is damaged".to_owned())));
            }
        }
        if self.files.iter().any(|file| usize::from(file.folder) >= self.folders.len()) {
            hands.gap("Files that go on in another cabinet");
        }
    }
}

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    match Cabinet::read(bytes) {
        Some(cabinet) => cabinet.each(hands, |index, name| (index, name.to_owned())),
        None => hands.gap("The cabinet is damaged"),
    }
}
