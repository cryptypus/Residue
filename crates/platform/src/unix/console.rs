//! Console helpers on macOS/Unix.

use std::io;

pub fn local_clock() -> (u16, u16, u16, u16) {
    let mut now: libc::time_t = 0;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe {
        libc::time(&raw mut now);
        libc::localtime_r(&raw const now, &raw mut tm);
    }
    let mut tv = libc::timeval { tv_sec: 0, tv_usec: 0 };
    unsafe {
        libc::gettimeofday(&raw mut tv, std::ptr::null_mut());
    }
    (tm.tm_hour.max(0) as u16, tm.tm_min.max(0) as u16, tm.tm_sec.max(0) as u16, (tv.tv_usec / 1000).max(0) as u16)
}

pub fn is_visible() -> bool {
    false
}

pub fn set_visible(_show: bool) -> io::Result<bool> {
    Ok(false)
}

pub fn write(text: &str) {
    eprint!("{text}");
}
