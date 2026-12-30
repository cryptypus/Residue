//! A network card that exists only in software, from WireGuard's Wintun. Everything the machine sends comes out here. Only used inside the sandbox.

use std::{ffi::c_void, io, net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket}, os::windows::io::AsRawSocket, path::Path, ptr, slice, time::Duration};

use windows::{
    Win32::{
        Foundation::{ERROR_NO_MORE_ITEMS, FreeLibrary, GetLastError, HANDLE, HMODULE},
        Networking::WinSock::{IP_UNICAST_IF, IPPROTO_IP, SOCKET, setsockopt},
        System::{LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LOAD_LIBRARY_SEARCH_USER_DIRS, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW}, Threading::WaitForSingleObject},
    },
    core::{GUID, HSTRING, PCSTR, PCWSTR, w},
};

type Create = unsafe extern "system" fn(PCWSTR, PCWSTR, *const GUID) -> *mut c_void;
type Close = unsafe extern "system" fn(*mut c_void);
type Start = unsafe extern "system" fn(*mut c_void, u32) -> *mut c_void;
type Event = unsafe extern "system" fn(*mut c_void) -> HANDLE;
type Receive = unsafe extern "system" fn(*mut c_void, *mut u32) -> *mut u8;
type Packet = unsafe extern "system" fn(*mut c_void, *mut u8);
type Allocate = unsafe extern "system" fn(*mut c_void, u32) -> *mut u8;

const ROOM: u32 = 8 << 20;
pub const NAME: &str = "Residue";

pub struct Tunnel {
    library: HMODULE,
    adapter: *mut c_void,
    session: *mut c_void,
    event: HANDLE,
    receive: Receive,
    release: Packet,
    allocate: Allocate,
    send: Packet,
    end: Close,
    close: Close,
}

// SAFETY: its functions may be called from any thread, and this is used by one at a time.
unsafe impl Send for Tunnel {}

impl Tunnel {
    pub fn new(library: &Path) -> io::Result<Self> {
        let failed = |_| io::Error::last_os_error();
        // SAFETY: the types are those of Wintun 0.14, and everything lives until `drop`.
        unsafe {
            let flags = if library.is_absolute() { LOAD_WITH_ALTERED_SEARCH_PATH } else { LOAD_LIBRARY_SEARCH_SYSTEM32 | LOAD_LIBRARY_SEARCH_USER_DIRS };
            let library = LoadLibraryExW(&HSTRING::from(library), None, flags).map_err(failed)?;
            let find = |name: &'static [u8]| GetProcAddress(library, PCSTR(name.as_ptr())).ok_or_else(|| io::Error::other("This is another version of Wintun"));
            macro_rules! get { ($name:literal as $kind:ty) => { std::mem::transmute::<unsafe extern "system" fn() -> isize, $kind>(find(concat!($name, "\0").as_bytes())?) } }
            let create = get!("WintunCreateAdapter" as Create);
            let start = get!("WintunStartSession" as Start);
            let event = get!("WintunGetReadWaitEvent" as Event);
            let close = get!("WintunCloseAdapter" as Close);
            let (receive, release) = (get!("WintunReceivePacket" as Receive), get!("WintunReleaseReceivePacket" as Packet));
            let (allocate, send, end) = (get!("WintunAllocateSendPacket" as Allocate), get!("WintunSendPacket" as Packet), get!("WintunEndSession" as Close));
            let adapter = create(PCWSTR(HSTRING::from(NAME).as_ptr()), w!("Residue"), ptr::null());
            if adapter.is_null() {
                return Err(io::Error::last_os_error());
            }
            let session = start(adapter, ROOM);
            if session.is_null() {
                let why = io::Error::last_os_error();
                close(adapter);
                return Err(why);
            }
            Ok(Self { library, adapter, session, event: event(session), receive, release, allocate, send, end, close })
        }
    }

    pub fn receive(&mut self, patience: Duration) -> io::Result<Option<Vec<u8>>> {
        for is_last in [false, true] {
            let mut size = 0;
            // SAFETY: the packet belongs to us until it is given back, and has this size.
            unsafe {
                let packet = (self.receive)(self.session, &raw mut size);
                if !packet.is_null() {
                    let copy = slice::from_raw_parts(packet, size as usize).to_vec();
                    (self.release)(self.session, packet);
                    return Ok(Some(copy));
                }
                if GetLastError() != ERROR_NO_MORE_ITEMS {
                    return Err(io::Error::last_os_error());
                }
                if is_last || patience.is_zero() {
                    return Ok(None);
                }
                WaitForSingleObject(self.event, patience.as_millis() as u32);
            }
        }
        Ok(None)
    }

    pub fn send(&mut self, packet: &[u8]) -> io::Result<()> {
        // SAFETY: Wintun gives a place of exactly this size, or nothing when it is full. Then the packet is lost, as on any network.
        unsafe {
            let place = (self.allocate)(self.session, packet.len() as u32);
            if !place.is_null() {
                ptr::copy_nonoverlapping(packet.as_ptr(), place, packet.len());
                (self.send)(self.session, place);
            }
        }
        Ok(())
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        // SAFETY: in the order that Wintun asks for.
        unsafe {
            (self.end)(self.session);
            (self.close)(self.adapter);
            let _ = FreeLibrary(self.library);
        }
    }
}

/// Lets a socket use one network card, whatever the routes say.
fn bind(socket: SOCKET, card: u32) -> io::Result<()> {
    // SAFETY: the value has the size that Windows expects.
    if unsafe { setsockopt(socket, IPPROTO_IP.0, IP_UNICAST_IF, Some(&card.to_be_bytes())) } == 0 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// A connection past the tunnel, through the card with this number.
pub fn connect(to: SocketAddrV4, card: u32, patience: Duration) -> io::Result<TcpStream> {
    use windows::Win32::Networking::WinSock::{AF_INET, SOCK_STREAM, socket};
    use std::os::windows::io::FromRawSocket;
    // Makes sure that the network of Windows has begun.
    drop(UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?);
    // SAFETY: the socket becomes ours right away.
    let stream = unsafe { TcpStream::from_raw_socket(socket(i32::from(AF_INET.0), SOCK_STREAM, 0).map_err(|_| io::Error::last_os_error())?.0 as _) };
    bind(SOCKET(stream.as_raw_socket() as usize), card)?;
    let address: std::net::SocketAddr = to.into();
    finish(stream, address, patience)
}

fn finish(stream: TcpStream, to: std::net::SocketAddr, patience: Duration) -> io::Result<TcpStream> {
    use windows::Win32::Networking::WinSock::{AF_INET, FD_SET, IN_ADDR, SOCKADDR, SOCKADDR_IN, TIMEVAL, connect, select};
    let std::net::SocketAddr::V4(to) = to else { return Err(io::ErrorKind::Unsupported.into()) };
    let socket = SOCKET(stream.as_raw_socket() as usize);
    let address = SOCKADDR_IN { sin_family: AF_INET, sin_port: to.port().to_be(), sin_addr: IN_ADDR { S_un: windows::Win32::Networking::WinSock::IN_ADDR_0 { S_addr: u32::from_ne_bytes(to.ip().octets()) } }, ..Default::default() };
    stream.set_nonblocking(true)?;
    // SAFETY: all structures are ours and have the sizes that are given.
    let is_open = unsafe {
        connect(socket, (&raw const address).cast::<SOCKADDR>(), size_of_val(&address) as i32);
        let mut ready = FD_SET { fd_count: 1, ..Default::default() };
        ready.fd_array[0] = socket;
        let time = TIMEVAL { tv_sec: patience.as_secs() as i32, tv_usec: 0 };
        select(0, None, Some(&raw mut ready), None, Some(&raw const time)) == 1
    };
    if !is_open {
        return Err(stream.take_error()?.unwrap_or_else(|| io::ErrorKind::TimedOut.into()));
    }
    stream.set_nonblocking(false)?;
    Ok(stream)
}

pub fn datagrams(card: u32) -> io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    bind(SOCKET(socket.as_raw_socket() as usize), card)?;
    Ok(socket)
}
