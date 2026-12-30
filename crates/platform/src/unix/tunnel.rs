//! Wintun virtual network adapter stub on macOS/Unix (Windows sandbox guest only).

use std::{
    io,
    net::{SocketAddrV4, TcpStream, UdpSocket},
    path::Path,
    time::Duration,
};

pub const NAME: &str = "Residue";

pub struct Tunnel;

impl Tunnel {
    pub fn new(_library: &Path) -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Wintun sandbox networking is only available on Windows"))
    }

    pub fn receive(&mut self, _patience: Duration) -> io::Result<Option<Vec<u8>>> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Wintun sandbox networking is only available on Windows"))
    }

    pub fn send(&mut self, _packet: &[u8]) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Wintun sandbox networking is only available on Windows"))
    }
}

pub fn connect(_to: SocketAddrV4, _card: u32, _patience: Duration) -> io::Result<TcpStream> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Wintun sandbox networking is only available on Windows"))
}

pub fn datagrams(_card: u32) -> io::Result<UdpSocket> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Wintun sandbox networking is only available on Windows"))
}
