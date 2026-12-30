//! Packets in a file that Wireshark opens. The keys of opened connections are in it, so it shows their contents too.

use std::{fs::File, io::{self, BufWriter, Write}, path::Path, time::{SystemTime, UNIX_EPOCH}};

const MOST: u64 = 1 << 30;

pub struct Capture {
    file: BufWriter<File>,
    size: u64,
    is_full: bool,
}

impl Capture {
    pub fn create(path: &Path) -> io::Result<Self> {
        let mut capture = Self { file: BufWriter::new(File::create_new(path)?), size: 0, is_full: false };
        // The section, and one interface with bare IP packets.
        capture.block(0x0a0d_0d0a, &[0x1a2b_3c4du32.to_le_bytes().as_slice(), &1u16.to_le_bytes(), &0u16.to_le_bytes(), &u64::MAX.to_le_bytes()].concat())?;
        capture.block(1, &[101u16.to_le_bytes().as_slice(), &0u16.to_le_bytes(), &0u32.to_le_bytes()].concat())?;
        Ok(capture)
    }

    fn block(&mut self, kind: u32, body: &[u8]) -> io::Result<()> {
        let padded = body.len().next_multiple_of(4);
        let size = padded as u32 + 12;
        if self.size + u64::from(size) > MOST {
            self.is_full = true;
            return Ok(());
        }
        self.size += u64::from(size);
        self.file.write_all(&kind.to_le_bytes())?;
        self.file.write_all(&size.to_le_bytes())?;
        self.file.write_all(body)?;
        self.file.write_all(&[0; 3][..padded - body.len()])?;
        self.file.write_all(&size.to_le_bytes())
    }

    pub fn packet(&mut self, packet: &[u8]) -> io::Result<()> {
        let time = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_micros() as u64);
        let length = (packet.len() as u32).to_le_bytes();
        let head = [0u32.to_le_bytes(), ((time >> 32) as u32).to_le_bytes(), (time as u32).to_le_bytes(), length, length].concat();
        self.block(6, &[&head, packet].concat())
    }

    /// Lines of an NSS key log.
    pub fn secrets(&mut self, lines: &str) -> io::Result<()> {
        self.block(10, &[0x544c_534bu32.to_le_bytes().as_slice(), &(lines.len() as u32).to_le_bytes(), lines.as_bytes()].concat())
    }

    pub fn is_full(&self) -> bool {
        self.is_full
    }

    pub fn finish(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
