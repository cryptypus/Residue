//! Icon extraction stub on macOS/Unix.

pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn of_program(_path: &str, _size: u32) -> Option<Icon> {
    None
}
