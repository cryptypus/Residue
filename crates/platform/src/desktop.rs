//! Windows on the desktop: what they show, which buttons they have, and pressing them. Only used inside the sandbox.

use std::{io, mem::size_of};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HDC, ReleaseDC, SRCCOPY, SelectObject},
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        UI::{
            Accessibility::{
                CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationInvokePattern, IUIAutomationSelectionItemPattern, IUIAutomationTogglePattern, ToggleState_On, TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
                UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId, UIA_InvokePatternId, UIA_RadioButtonControlTypeId, UIA_SelectionItemPatternId, UIA_TitleBarControlTypeId, UIA_TogglePatternId,
            },
            Input::KeyboardAndMouse::{
                INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_WHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
                MOUSEEVENTF_RIGHTUP, MOUSEINPUT, SendInput, VIRTUAL_KEY,
            },
            WindowsAndMessaging::{EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, SM_CXSCREEN, SM_CYSCREEN},
        },
    },
    core::{BOOL, Interface},
};

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Red, green and blue; rows from top to bottom.
    pub rgb: Vec<u8>,
}

struct Screen(HDC, Option<HWND>);

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: it came from GetDC for the same window.
        unsafe { ReleaseDC(self.1, self.0) };
    }
}

/// Draws into memory of our own and takes the pixels from there.
fn picture(width: i32, height: i32, draw: impl FnOnce(HDC, HDC) -> bool) -> Option<Picture> {
    const MOST: i32 = 8192;
    if !(1..=MOST).contains(&width) || !(1..=MOST).contains(&height) {
        return None;
    }
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: all objects are ours and are freed below. The buffer has 4 bytes for each pixel.
    let is_done = unsafe {
        let screen = Screen(GetDC(None), None);
        let memory = CreateCompatibleDC(Some(screen.0));
        let bitmap = CreateCompatibleBitmap(screen.0, width, height);
        let before = SelectObject(memory, bitmap.into());
        let is_drawn = draw(memory, screen.0);
        SelectObject(memory, before);
        let mut about = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: width, biHeight: -height, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let rows = GetDIBits(memory, bitmap, 0, height as u32, Some(pixels.as_mut_ptr().cast()), &raw mut about, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        is_drawn && rows == height
    };
    is_done.then(|| Picture { width: width as u32, height: height as u32, rgb: pixels.as_chunks::<4>().0.iter().flat_map(|[blue, green, red, _]| [*red, *green, *blue]).collect() })
}

/// The whole main screen.
pub fn screen() -> Option<Picture> {
    // SAFETY: only asks.
    let (width, height) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    // SAFETY: both are valid while this runs, and the size is that of both.
    picture(width, height, |to, from| unsafe { BitBlt(to, 0, 0, width, height, Some(from), 0, 0, SRCCOPY) }.is_ok())
}

/// One window, also if something is in front of it.
pub fn window(window: isize) -> Option<Picture> {
    const WITH_EVERYTHING: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);
    let window = HWND(window as *mut _);
    let mut area = RECT::default();
    // SAFETY: a window that is gone only gives an error.
    unsafe { GetWindowRect(window, &raw mut area) }.ok()?;
    // SAFETY: as above.
    picture(area.right - area.left, area.bottom - area.top, |to, _| unsafe { PrintWindow(window, to, WITH_EVERYTHING) }.as_bool())
}

/// The visible windows of some processes, the front one first.
pub fn windows_of(processes: &[u32]) -> Vec<isize> {
    struct Search<'a>(&'a [u32], Vec<isize>);
    unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: it is the one from below, which waits for us.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let mut process = 0;
        // SAFETY: only asks.
        let is_visible = unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            IsWindowVisible(window).as_bool()
        };
        if is_visible && search.0.contains(&process) {
            search.1.push(window.0 as isize);
        }
        true.into()
    }
    let mut search = Search(processes, vec![]);
    // SAFETY: `search` lives until all windows were seen.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut search as isize)) };
    search.1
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
    /// Checked or chosen.
    pub is_on: bool,
}

/// Reads and presses buttons the way tools for blind people do.
pub struct Hands(IUIAutomation2);

/// The buttons of one window. They can be pressed as long as this lives.
pub struct Buttons(Vec<(Control, IUIAutomationElement)>);

impl Hands {
    /// Only for the thread that made it.
    pub fn new() -> io::Result<Self> {
        // SAFETY: a second call on the same thread does no harm.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let hands: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            // A window that hangs must not hang us.
            hands.SetConnectionTimeout(2000)?;
            hands.SetTransactionTimeout(2000)?;
            Ok(Self(hands))
        }
    }

    pub fn buttons(&self, window: isize) -> io::Result<Buttons> {
        const MOST: i32 = 200;
        let kinds = [(UIA_ButtonControlTypeId, Kind::Button), (UIA_CheckBoxControlTypeId, Kind::Check), (UIA_RadioButtonControlTypeId, Kind::Radio)];
        // SAFETY: every object is checked before it is used. A window that is gone gives errors.
        unsafe {
            let is = |kind: UIA_CONTROLTYPE_ID| self.0.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into());
            let wanted = self.0.CreateOrCondition(&is(kinds[0].0)?, &self.0.CreateOrCondition(&is(kinds[1].0)?, &is(kinds[2].0)?)?)?;
            let found = self.0.ElementFromHandle(HWND(window as *mut _))?.FindAll(TreeScope_Descendants, &wanted)?;
            let up = self.0.ControlViewWalker()?;
            let mut all = Vec::new();
            for index in 0..found.Length()?.min(MOST) {
                let element = found.GetElement(index)?;
                let kind = element.CurrentControlType()?;
                let Some((_, kind)) = kinds.iter().find(|(id, _)| *id == kind) else { continue };
                if element.CurrentIsOffscreen()?.as_bool() {
                    continue;
                }
                // Those of the window itself. Its X ends a program instead of leading on.
                if up.GetParentElement(&element).and_then(|parent| parent.CurrentControlType()).is_ok_and(|parent| parent == UIA_TitleBarControlTypeId) {
                    continue;
                }
                let is_on = match kind {
                    Kind::Button => false,
                    Kind::Check => element.GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId).and_then(|check| check.CurrentToggleState()).is_ok_and(|state| state == ToggleState_On),
                    Kind::Radio => element.GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId).and_then(|choice| choice.CurrentIsSelected()).is_ok_and(|is_on| is_on.as_bool()),
                };
                let name = String::from_utf16_lossy(&element.CurrentName()?).chars().take(200).collect();
                all.push((Control { kind: *kind, name, is_enabled: element.CurrentIsEnabled()?.as_bool(), is_on }, element));
            }
            Ok(Buttons(all))
        }
    }
}

impl Buttons {
    pub fn all(&self) -> Vec<Control> {
        self.0.iter().map(|(control, _)| control.clone()).collect()
    }

    pub fn press(&self, index: usize) -> io::Result<()> {
        let Some((control, element)) = self.0.get(index) else { return Err(io::ErrorKind::NotFound.into()) };
        // SAFETY: the element answers with an error if it is gone.
        unsafe {
            match control.kind {
                Kind::Button => element.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke()?,
                Kind::Check => element.GetCurrentPattern(UIA_TogglePatternId)?.cast::<IUIAutomationTogglePattern>()?.Toggle()?,
                Kind::Radio => element.GetCurrentPattern(UIA_SelectionItemPatternId)?.cast::<IUIAutomationSelectionItemPattern>()?.Select()?,
            }
        }
        Ok(())
    }
}

fn send(inputs: &[INPUT]) {
    // SAFETY: a plain list.
    unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
}

fn mouse(x: f32, y: f32, flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: (x.clamp(0.0, 1.0) * 65535.0) as i32, dy: (y.clamp(0.0, 1.0) * 65535.0) as i32, mouseData: data as u32, dwFlags: flags | MOUSEEVENTF_ABSOLUTE, ..Default::default() } } }
}

/// Moves the mouse to a place, from 0 to 1 across the screen.
pub fn point(x: f32, y: f32) {
    send(&[mouse(x, y, MOUSEEVENTF_MOVE, 0)]);
}

/// Turns the wheel at a place. Up is more than 0.
pub fn scroll(x: f32, y: f32, by: i32) {
    const ONE: i32 = 120;
    send(&[mouse(x, y, MOUSEEVENTF_MOVE, 0), mouse(x, y, MOUSEEVENTF_WHEEL, by.clamp(-20, 20) * ONE)]);
}

/// Presses keys together and lets them go again.
pub fn chord(codes: &[u8]) {
    let down = codes.iter().map(|code| key((*code).into(), 0, KEYBD_EVENT_FLAGS(0)));
    let up = codes.iter().rev().map(|code| key((*code).into(), 0, KEYEVENTF_KEYUP));
    send(&down.chain(up).collect::<Vec<_>>());
}

/// Clicks at a place, from 0 to 1 across the screen.
pub fn click(x: f32, y: f32, is_right: bool) {
    let mouse = |flags| mouse(x, y, flags, 0);
    let (down, up) = if is_right { (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP) } else { (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP) };
    send(&[mouse(MOUSEEVENTF_MOVE), mouse(MOUSEEVENTF_MOVE | down), mouse(MOUSEEVENTF_MOVE | up)]);
}

fn key(code: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(code), wScan: scan, dwFlags: flags, ..Default::default() } } }
}

/// Presses a key by its number, such as 13 for Enter.
pub fn press(code: u8) {
    send(&[key(code.into(), 0, KEYBD_EVENT_FLAGS(0)), key(code.into(), 0, KEYEVENTF_KEYUP)]);
}

pub fn write(text: &str) {
    send(&text.encode_utf16().flat_map(|unit| [key(0, unit, KEYEVENTF_UNICODE), key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP)]).collect::<Vec<_>>());
}
