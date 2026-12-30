//! Shortcuts can start anything, with any arguments, behind any icon.

use crate::Report;

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn number(&self, at: usize) -> Option<usize> {
        Some(u32::from_le_bytes(self.bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    }

    fn short(&mut self) -> Option<usize> {
        let value = u16::from_le_bytes(self.bytes.get(self.at..self.at + 2)?.try_into().ok()?);
        self.at += 2;
        Some(usize::from(value))
    }
}

pub fn look(bytes: &[u8], report: &mut Report) {
    if read(bytes, report).is_none() {
        report.gap("The shortcut is damaged");
    }
}

fn read(bytes: &[u8], report: &mut Report) -> Option<()> {
    let mut reader = Reader { bytes, at: 0x4c };
    let flags = reader.number(0x14)?;
    if flags & 1 != 0 {
        let length = reader.short()?;
        reader.at = reader.at.checked_add(length)?;
    }
    if flags & 2 != 0 {
        let start = reader.at;
        let size = reader.number(start)?;
        if reader.number(start + 8)? & 1 != 0 {
            let from = start.checked_add(reader.number(start + 16)?)?;
            let text = bytes.get(from..)?;
            let end = text.iter().position(|byte| *byte == 0)?;
            report.fact("Opens", String::from_utf8_lossy(&text[..end.min(500)]));
        }
        reader.at = start.checked_add(size)?;
    }
    let is_wide = flags & 0x80 != 0;
    for (flag, title) in [(4, "Description"), (8, "Relative path"), (16, "Works in"), (32, "Arguments"), (64, "Icon")] {
        if flags & flag == 0 {
            continue;
        }
        let length = reader.short()?;
        let size = if is_wide { length * 2 } else { length };
        let data = bytes.get(reader.at..reader.at.checked_add(size)?)?;
        reader.at += size;
        let text = if is_wide { String::from_utf16_lossy(&data.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect::<Vec<_>>()) } else { String::from_utf8_lossy(data).into_owned() };
        if title == "Arguments" && text.chars().count() > 260 {
            report.fact("Long arguments", "More than the properties of a shortcut can show");
        }
        report.fact(title, text);
    }
    Some(())
}
