//! Optional live Windows console window for real-time ANSI log output. Hidden by default.

use std::io;

use windows::{
    Win32::{
        System::{
            Console::{
                AllocConsole, CONSOLE_MODE, ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                GetConsoleMode, GetConsoleWindow, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleMode,
                SetConsoleOutputCP, SetConsoleTitleW, WriteConsoleW,
            },
            SystemInformation::GetLocalTime,
        },
        UI::WindowsAndMessaging::{
            DeleteMenu, GetSystemMenu, IsWindowVisible, MF_BYCOMMAND, SC_CLOSE, SW_HIDE, SW_SHOW, ShowWindow,
        },
    },
    core::HSTRING,
};

/// Current local wall-clock time as `(hour, minute, second, millisecond)`.
pub fn local_clock() -> (u16, u16, u16, u16) {
    // SAFETY: `GetLocalTime` writes into a valid `SYSTEMTIME` and returns it.
    let now = unsafe { GetLocalTime() };
    (now.wHour, now.wMinute, now.wSecond, now.wMilliseconds)
}

/// Whether the attached console window is currently visible.
pub fn is_visible() -> bool {
    // SAFETY: Win32 query only.
    unsafe {
        let hwnd = GetConsoleWindow();
        !hwnd.0.is_null() && IsWindowVisible(hwnd).as_bool()
    }
}

/// Shows or hides the Windows console window. Lazily allocates one only on first show.
pub fn set_visible(show: bool) -> io::Result<bool> {
    // SAFETY: standard Win32 console allocation, mode configuration, and window show/hide.
    unsafe {
        let mut hwnd = GetConsoleWindow();
        if show && hwnd.0.is_null() {
            AllocConsole().map_err(io::Error::from)?;
            hwnd = GetConsoleWindow();
            let _ = SetConsoleTitleW(&HSTRING::from("Residue — Live Console"));
            let _ = SetConsoleOutputCP(65001);
            if let Ok(stdout) = GetStdHandle(STD_OUTPUT_HANDLE) {
                let mut mode = CONSOLE_MODE(0);
                if GetConsoleMode(stdout, &raw mut mode).is_ok() {
                    let _ = SetConsoleMode(stdout, mode | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }
            // Prevent clicking X on the console window from killing the GUI process.
            if !hwnd.0.is_null() {
                let menu = GetSystemMenu(hwnd, false);
                if !menu.0.is_null() {
                    let _ = DeleteMenu(menu, SC_CLOSE, MF_BYCOMMAND);
                }
            }
        }
        if !hwnd.0.is_null() {
            let _ = ShowWindow(hwnd, if show { SW_SHOW } else { SW_HIDE });
        }
        Ok(is_visible())
    }
}

/// Writes UTF-8 text (including ANSI color escapes) directly to the attached console, if any.
pub fn write(text: &str) {
    // SAFETY: writes a valid UTF-16 slice to `STD_OUTPUT_HANDLE` when a console is attached.
    unsafe {
        if GetConsoleWindow().0.is_null() {
            return;
        }
        let Ok(stdout) = GetStdHandle(STD_OUTPUT_HANDLE) else { return };
        let wide: Vec<u16> = text.encode_utf16().collect();
        let mut written = 0u32;
        let _ = WriteConsoleW(stdout, &wide, Some(&raw mut written), None);
    }
}
