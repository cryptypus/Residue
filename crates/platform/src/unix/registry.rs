//! Registry stubs on macOS/Unix (macOS has no Windows Registry).

use std::io;

use residue_core::snapshot::{Key, Value};

#[derive(Debug, Clone)]
pub struct Root {
    pub path: String,
}

pub fn usual_roots() -> Vec<Root> {
    Vec::new()
}

pub fn fingerprint(data: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in data {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

pub fn read(_roots: &[Root], _with_data: bool) -> (Vec<Key>, Vec<String>) {
    (Vec::new(), Vec::new())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Data {
    pub kind: u32,
    pub bytes: Vec<u8>,
}

pub fn look(_path: &str) -> io::Result<Option<(Vec<Value>, Vec<String>)>> {
    Ok(None)
}

pub fn get(_path: &str, _name: &str) -> io::Result<Option<Data>> {
    Ok(None)
}

pub fn put(_path: &str, _name: &str, _data: &Data) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows registry is not available on macOS"))
}

pub fn put_key(_path: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows registry is not available on macOS"))
}

pub fn remove_value(_path: &str, _name: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows registry is not available on macOS"))
}

pub fn remove_empty_key(_path: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows registry is not available on macOS"))
}

pub fn from_units(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

pub fn raw_text(_path: &str, _name: &str) -> Option<String> {
    None
}

pub fn text(_path: &str, _name: &str) -> Option<String> {
    None
}

pub fn number(_path: &str, _name: &str) -> Option<u32> {
    None
}

pub fn shown(_path: &str, _name: &str) -> Option<String> {
    None
}

pub fn text_data(text: &str) -> Data {
    let mut bytes = Vec::with_capacity((text.len() + 1) * 2);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&0u16.to_le_bytes());
    Data { kind: 1, bytes }
}

pub fn fill_in(text: &str) -> String {
    text.to_owned()
}
