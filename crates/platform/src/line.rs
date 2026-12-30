//! A line between this PC and a virtual machine that needs no network. It is a socket of Hyper-V.

use std::{io, net::{TcpListener, TcpStream}, os::windows::io::FromRawSocket, sync::Once, time::{Duration, Instant}};

use windows::{
    Win32::{
        Networking::WinSock::{ADDRESS_FAMILY, AF_HYPERV, SOCK_STREAM, SOCKADDR, SOCKET, SOCKET_ERROR, WSACleanup, WSADATA, WSAGetLastError, WSAStartup, FD_SET, TIMEVAL, accept, bind, closesocket, connect, listen, select, socket},
        System::Hypervisor::{HV_PROTOCOL_RAW, SOCKADDR_HV},
    },
    core::GUID,
};

/// The number of our service. Windows wants it to end like this.
pub const SERVICE: GUID = GUID::from_u128(SERVICE_NUMBER);
pub const SERVICE_NUMBER: u128 = 0x0000_7265_facb_11e6_bd58_6400_6a79_86d3;
/// The PC that the machine runs on.
const ANYBODY: GUID = GUID::from_u128(0);

struct Socket(SOCKET);

impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: it is ours.
        unsafe { closesocket(self.0) };
    }
}

fn error() -> io::Error {
    // SAFETY: only asks.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() }.0)
}

fn new() -> io::Result<Socket> {
    static BEGIN: Once = Once::new();
    BEGIN.call_once(|| {
        let mut about = WSADATA::default();
        // SAFETY: the structure is ours. It is never ended, like in every program with a network.
        if unsafe { WSAStartup(0x0202, &raw mut about) } != 0 {
            // SAFETY: nothing was begun.
            unsafe { WSACleanup() };
        }
    });
    // SAFETY: plain numbers.
    unsafe { socket(i32::from(AF_HYPERV), SOCK_STREAM, HV_PROTOCOL_RAW as i32) }.map(Socket).map_err(|_| error())
}

fn place(machine: GUID) -> SOCKADDR_HV {
    SOCKADDR_HV { Family: ADDRESS_FAMILY(AF_HYPERV), Reserved: 0, VmId: machine, ServiceId: SERVICE }
}

fn into_stream(socket: Socket) -> TcpStream {
    let raw = socket.0.0;
    std::mem::forget(socket);
    // SAFETY: the socket is ours, and reading, writing and closing work the same for this kind.
    unsafe { TcpStream::from_raw_socket(raw as _) }
}

/// Calls a machine until it answers.
pub fn call(machine: u128, patience: Duration, should_end: impl Fn() -> bool) -> io::Result<TcpStream> {
    let to = place(GUID::from_u128(machine));
    let since = Instant::now();
    loop {
        let socket = new()?;
        // SAFETY: the address has the size that is given.
        if unsafe { connect(socket.0, (&raw const to).cast::<SOCKADDR>(), size_of_val(&to) as i32) } != SOCKET_ERROR {
            return Ok(into_stream(socket));
        }
        let why = error();
        if should_end() || since.elapsed() > patience {
            return Err(why);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Waits inside the machine for calls.
pub struct Phone(Socket);

impl Phone {
    pub fn new() -> io::Result<Self> {
        let (socket, own) = (new()?, place(ANYBODY));
        // SAFETY: the address has the size that is given.
        let is_ready = unsafe { bind(socket.0, (&raw const own).cast::<SOCKADDR>(), size_of_val(&own) as i32) != SOCKET_ERROR && listen(socket.0, 1) != SOCKET_ERROR };
        if is_ready { Ok(Self(socket)) } else { Err(error()) }
    }

    /// The next call, or nothing if none came in time.
    pub fn wait(&self, patience: Duration) -> io::Result<Option<TcpStream>> {
        let mut ready = FD_SET { fd_count: 1, ..Default::default() };
        ready.fd_array[0] = self.0.0;
        let time = TIMEVAL { tv_sec: patience.as_secs() as i32, tv_usec: 0 };
        // SAFETY: the list has one socket, which is ours.
        match unsafe { select(0, Some(&raw mut ready), None, None, Some(&raw const time)) } {
            0 => return Ok(None),
            SOCKET_ERROR => return Err(error()),
            _ => {}
        }
        // SAFETY: nobody asks who calls.
        unsafe { accept(self.0.0, None, None) }.map(|socket| Some(into_stream(Socket(socket)))).map_err(|_| error())
    }
}

/// Two ends of the same line on this PC, for tests.
pub fn pair() -> io::Result<(TcpStream, TcpStream)> {
    let door = TcpListener::bind(("127.0.0.1", 0))?;
    let one = TcpStream::connect(door.local_addr()?)?;
    Ok((one, door.accept()?.0))
}
