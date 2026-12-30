//! Native Windows desktop notifications via the Shell tray balloon API (rendered as Windows 10/11 toasts).

use std::time::Duration;

use windows::{
    Win32::{
        UI::{
            Shell::{
                NIF_ICON, NIF_INFO, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
                Shell_NotifyIconW,
            },
            WindowsAndMessaging::{
                CreateWindowExW, DestroyWindow, HWND_MESSAGE, IDI_WARNING, LoadIconW,
                WINDOW_EX_STYLE, WINDOW_STYLE,
            },
        },
    },
    core::w,
};

/// Copies `text` into a fixed-size UTF-16 buffer, always NUL-terminated without splitting surrogate pairs.
pub(crate) fn copy_wide<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0u16; N];
    if N <= 1 {
        return out;
    }
    let mut at = 0;
    for ch in text.chars() {
        let mut buf = [0u16; 2];
        let units = ch.encode_utf16(&mut buf);
        if at + units.len() >= N {
            break;
        }
        out[at..at + units.len()].copy_from_slice(units);
        at += units.len();
    }
    out
}

/// Shows a native Windows warning notification without blocking the caller.
pub fn warn(title: &str, body: &str) {
    let title = title.to_owned();
    let body = body.to_owned();
    let _ = std::thread::Builder::new().name("residue-notify".into()).spawn(move || {
        show_warning(&title, &body, Duration::from_secs(15));
    });
}

fn show_warning(title: &str, body: &str, keep: Duration) {
    // SAFETY: creates a temporary message-only window, registers a transient tray notification
    // with valid fixed-size UTF-16 buffers, waits briefly so Windows does not cancel the toast,
    // then removes the icon and destroys the window.
    unsafe {
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("STATIC"),
            w!("Residue"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        ) else {
            return;
        };
        let icon = LoadIconW(None, IDI_WARNING).unwrap_or_default();
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_TIP | NIF_INFO,
            hIcon: icon,
            szTip: copy_wide::<128>("Residue"),
            szInfoTitle: copy_wide::<64>(title),
            szInfo: copy_wide::<256>(body),
            dwInfoFlags: NIIF_WARNING,
            ..Default::default()
        };
        if Shell_NotifyIconW(NIM_ADD, &raw const data).as_bool() {
            std::thread::sleep(keep);
            let _ = Shell_NotifyIconW(NIM_DELETE, &raw const data);
        }
        let _ = DestroyWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::copy_wide;

    #[test]
    fn wide_buffer_is_nul_terminated_and_truncates_cleanly() {
        let ok = copy_wide::<8>("Residue");
        assert_eq!(ok[7], 0);
        assert_eq!(String::from_utf16_lossy(&ok[..7]), "Residue");

        let cut = copy_wide::<5>("Residue");
        assert_eq!(cut[4], 0);
        assert_eq!(String::from_utf16_lossy(&cut[..4]), "Resi");

        // Surrogate pair (2 UTF-16 code units) must not be split across the boundary.
        let emoji = copy_wide::<4>("ab😀c");
        assert_eq!(emoji[3], 0);
        assert_eq!(String::from_utf16_lossy(&emoji[..2]), "ab");
        assert_eq!(emoji[2], 0);
    }
}
