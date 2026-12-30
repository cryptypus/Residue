//! Loopback channel helpers on macOS/Unix (Hyper-V sockets are Windows-only).

use std::{
    io,
    net::{TcpListener, TcpStream},
    time::Duration,
};

pub const SERVICE_NUMBER: u128 = 0x0000_7265_facb_11e6_bd58_6400_6a79_86d3;

pub fn call(_machine: u128, _patience: Duration, _should_end: impl Fn() -> bool) -> io::Result<TcpStream> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Hyper-V sandbox sockets are only available on Windows"))
}

pub struct Phone;

impl Phone {
    pub fn new() -> io::Result<Self> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Hyper-V sandbox sockets are only available on Windows"))
    }

    pub fn wait(&self, _patience: Duration) -> io::Result<Option<TcpStream>> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Hyper-V sandbox sockets are only available on Windows"))
    }
}

/// A connected pair of local TCP streams, used by tests.
pub fn pair() -> io::Result<(TcpStream, TcpStream)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let client = TcpStream::connect(address)?;
    let (server, _) = listener.accept()?;
    Ok((client, server))
}
