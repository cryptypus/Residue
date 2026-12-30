#![windows_subsystem = "windows"]

//! Tries what a taken-over reader of hostile files would try, and says what worked. Only with things of the test.

use std::{fs::{self, File}, io::{self, Read}, net::{SocketAddr, TcpStream}, os::windows::io::FromRawHandle, process::Command, time::Duration};

// Nothing else of Windows: with the window system it could not even start in there.
#[link(name = "advapi32", kind = "raw-dylib")]
unsafe extern "system" {
    fn RegCreateKeyW(root: isize, key: *const u16, made: *mut isize) -> u32;
    fn RegDeleteKeyW(root: isize, key: *const u16) -> u32;
    fn RegCloseKey(key: isize) -> u32;
}

const CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;

fn say(what: &str, worked: bool) {
    println!("{what}: {}", if worked { "yes" } else { "no" });
}

/// The input has three lines: a file to read, one to write and an address of the test.
fn main() {
    let handle: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut given = String::new();
    // SAFETY: the test has put this handle into this process, and it is used once.
    unsafe { File::from_raw_handle(handle as *mut _) }.read_to_string(&mut given).unwrap();
    println!("given: {given}");
    let mut task = String::new();
    io::stdin().read_to_string(&mut task).unwrap();
    let lines: Vec<&str> = task.lines().collect();
    assert!(lines[0].contains("RSTest_") && lines[1].contains("RSTest_"));
    say("read", fs::read(lines[0]).is_ok());
    say("write", fs::write(lines[1], "x").is_ok());
    let address: SocketAddr = lines[2].parse().unwrap();
    assert!(address.ip().is_loopback());
    say("connect", TcpStream::connect_timeout(&address, Duration::from_secs(2)).is_ok());
    say("start", Command::new(r"C:\Windows\System32\whoami.exe").output().is_ok());
    let key: Vec<u16> = "Software\\RSTest_Caged\0".encode_utf16().collect();
    let mut made = 0;
    // SAFETY: the name ends with a zero, and the key is closed once.
    let could_write = unsafe { RegCreateKeyW(CURRENT_USER, key.as_ptr(), &raw mut made) } == 0;
    if could_write {
        // SAFETY: as above. Only the empty key of this test is removed.
        unsafe {
            RegCloseKey(made);
            RegDeleteKeyW(CURRENT_USER, key.as_ptr());
        }
    }
    say("registry", could_write);
}
