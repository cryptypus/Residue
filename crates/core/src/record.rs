//! Reads what the probe wrote. It sits in the memory of the watched app, so anything could be in it.

use residue_wire::{COMPLETE, LOADED, MOST_ARGS, RECORD, SPECS};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name<'a> {
    pub arg: u8,
    /// It was longer than there was room for.
    pub is_cut: bool,
    pub bytes: &'a [u8],
}

/// One call, or one library that was loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call<'a> {
    pub spec: u16,
    pub thread: u32,
    pub start: u64,
    /// 0 if it was written down before the call.
    pub end: u64,
    pub result: u64,
    pub args: [u64; MOST_ARGS],
    pub count: usize,
    pub frames: Vec<u64>,
    pub names: Vec<Name<'a>>,
}

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn long(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// None if anything about it is wrong. `position` is where it was found.
pub fn parse(bytes: &[u8], position: u64) -> Option<Call<'_>> {
    let state = word(bytes, 0)?;
    let spec = u16::from_le_bytes(*bytes.get(4..)?.first_chunk()?);
    let (count, frame_count) = (usize::from(*bytes.get(6)?), usize::from(*bytes.get(7)?));
    let is_known = spec == LOADED && count == 2 || SPECS.get(usize::from(spec)).is_some_and(|spec| spec.args.len() == count);
    if state & COMPLETE == 0 || (state & !COMPLETE) as usize != bytes.len() || long(bytes, 8)? != position || !is_known || frame_count > residue_wire::MOST_FRAMES {
        return None;
    }
    let text_length = word(bytes, 20)? as usize;
    let mut args = [0; MOST_ARGS];
    for (index, arg) in args.iter_mut().enumerate().take(count) {
        *arg = long(bytes, RECORD + index * 8)?;
    }
    let after_args = RECORD + count * 8;
    let frames = (0..frame_count).map(|index| long(bytes, after_args + index * 8)).collect::<Option<Vec<u64>>>()?;
    let mut text = bytes.get(after_args + frame_count * 8..)?.get(..text_length)?;
    let mut names = Vec::new();
    while let Some(([arg, is_cut, low, high], rest)) = text.split_first_chunk::<4>() {
        let length = usize::from(u16::from_le_bytes([*low, *high]));
        let name = rest.get(..length)?;
        names.push(Name { arg: *arg, is_cut: *is_cut != 0, bytes: name });
        text = rest.get((length + 1) & !1..).unwrap_or_default();
    }
    Some(Call { spec, thread: word(bytes, 16)?, start: long(bytes, 24)?, end: long(bytes, 32)?, result: long(bytes, 40)?, args, count, frames, names })
}

impl Name<'_> {
    pub fn wide(&self) -> String {
        let mut text = String::from_utf16_lossy(&self.bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>());
        if self.is_cut {
            text.push('…');
        }
        text
    }

    pub fn ansi(&self) -> String {
        self.bytes.iter().map(|byte| char::from(*byte)).chain(self.is_cut.then_some('…')).collect()
    }

    /// `{0f87369f-a4e5-4cfc-bd3e-73e6154572dd}`
    pub fn guid(&self) -> Option<String> {
        let bytes: [u8; 16] = self.bytes.try_into().ok()?;
        let [a, b, c, d, e, f, g, h, rest @ ..] = bytes;
        let end: String = rest.iter().enumerate().map(|(index, byte)| if index == 2 { format!("-{byte:02x}") } else { format!("{byte:02x}") }).collect();
        Some(format!("{{{:08x}-{:04x}-{:04x}-{end}}}", u32::from_le_bytes([a, b, c, d]), u16::from_le_bytes([e, f]), u16::from_le_bytes([g, h])))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(spec: u16, args: &[u64], frames: &[u64], names: &[(u8, &[u8])]) -> Vec<u8> {
        let mut text = Vec::new();
        for (arg, name) in names {
            text.extend([*arg, 0]);
            text.extend((name.len() as u16).to_le_bytes());
            text.extend(*name);
            text.resize(text.len().next_multiple_of(2), 0);
        }
        let size = (RECORD + (args.len() + frames.len()) * 8 + text.len()).next_multiple_of(8);
        let mut bytes = (COMPLETE | size as u32).to_le_bytes().to_vec();
        bytes.extend(spec.to_le_bytes());
        bytes.extend([args.len() as u8, frames.len() as u8]);
        bytes.extend(64u64.to_le_bytes());
        bytes.extend(7u32.to_le_bytes());
        bytes.extend((text.len() as u32).to_le_bytes());
        for number in [10u64, 20, 0].iter().chain(args).chain(frames) {
            bytes.extend(number.to_le_bytes());
        }
        bytes.extend(text);
        bytes.resize(size, 0);
        bytes
    }

    #[test]
    fn reads_a_record_and_refuses_a_damaged_one() {
        let close = SPECS.iter().position(|spec| spec.name == "NtClose").unwrap() as u16;
        let good = record(close, &[0x44], &[1, 2, 3], &[(0, b"a\0b\0c\0"), (0, b"odd")]);
        let call = parse(&good, 64).unwrap();
        assert_eq!((call.spec, call.thread, call.start, call.end, call.args[0], call.frames.as_slice()), (close, 7, 10, 20, 0x44, [1, 2, 3].as_slice()));
        assert_eq!((call.names[0].wide(), call.names[1].ansi()), ("abc".into(), "odd".into()));
        assert!(parse(&good, 72).is_none(), "it lies about its place");
        assert!(parse(&record(close, &[1, 2], &[], &[]), 64).is_none(), "too many arguments");
        assert!(parse(&record(9999, &[1], &[], &[]), 64).is_none(), "no such call");
        // Nothing that an app writes there may stop us. Every byte is tried with a few values, and every length.
        for length in 0..good.len() {
            assert!(parse(&good[..length], 64).is_none());
        }
        for at in 0..good.len() {
            for value in [0, 1, 0x7f, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[at] = value;
                for name in parse(&bad, 64).iter().flat_map(|call| &call.names) {
                    let _ = (name.wide(), name.ansi(), name.guid());
                }
            }
        }
    }

    #[test]
    fn writes_class_numbers_the_usual_way() {
        let bytes = [0x9f, 0x36, 0x87, 0x0f, 0xe5, 0xa4, 0xfc, 0x4c, 0xbd, 0x3e, 0x73, 0xe6, 0x15, 0x45, 0x72, 0xdd];
        assert_eq!(Name { arg: 0, is_cut: false, bytes: &bytes }.guid().unwrap(), "{0f87369f-a4e5-4cfc-bd3e-73e6154572dd}");
    }
}
