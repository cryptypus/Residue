//! Desktop automation and screenshot stubs on macOS/Unix (used only inside Windows sandbox guests).

use std::io;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

pub fn screen() -> Option<Picture> {
    None
}

pub fn window(_window: isize) -> Option<Picture> {
    None
}

pub fn windows_of(_processes: &[u32]) -> Vec<isize> {
    Vec::new()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Button,
    Check,
    Radio,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Control {
    pub kind: Kind,
    pub name: String,
    pub is_enabled: bool,
    pub is_on: bool,
}

pub struct Hands;
pub struct Buttons;

impl Hands {
    pub fn new() -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Desktop automation is only available in the Windows sandbox guest"))
    }

    pub fn buttons(&self, _window: isize) -> io::Result<Buttons> {
        Ok(Buttons)
    }
}

impl Buttons {
    pub fn all(&self) -> Vec<Control> {
        Vec::new()
    }

    pub fn press(&self, _index: usize) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Desktop automation is only available in the Windows sandbox guest"))
    }
}

pub fn point(_x: f32, _y: f32) {}
pub fn scroll(_x: f32, _y: f32, _by: i32) {}
pub fn chord(_codes: &[u8]) {}
pub fn click(_x: f32, _y: f32, _is_right: bool) {}
pub fn press(_code: u8) {}
pub fn write(_text: &str) {}
