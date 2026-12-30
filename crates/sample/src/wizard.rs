//! A window like that of an installer: terms, one more page, and the end. It stays outside of the screen, so that nobody is disturbed.

use std::{cell::RefCell, fs, time::Duration};

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::EnableWindow,
            WindowsAndMessaging::{
                BM_GETCHECK, BM_SETCHECK, BS_AUTORADIOBUTTON, BS_PUSHBUTTON, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HMENU, MSG, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SendMessageW, ShowWindow, TranslateMessage, WINDOW_STYLE, WM_COMMAND, WM_DESTROY,
                WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_GROUP, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
            },
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const ACCEPT: usize = 1;
const REFUSE: usize = 2;
const NEXT: usize = 3;
const CANCEL: usize = 4;

struct Wizard {
    folder: String,
    page: usize,
    controls: Vec<HWND>,
}

thread_local!(static WIZARD: RefCell<Option<Wizard>> = const { RefCell::new(None) });

fn control(window: HWND, name: &str, style: i32, place: (i32, i32), number: usize) -> HWND {
    let width = if style == BS_AUTORADIOBUTTON { 300 } else { 100 };
    // SAFETY: the window is ours, and the texts live until the call is over.
    unsafe {
        let style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style as u32) | if number == ACCEPT { WS_GROUP } else { WINDOW_STYLE(0) };
        CreateWindowExW(Default::default(), w!("BUTTON"), &HSTRING::from(name), style, place.0, place.1, width, 28, Some(window), Some(HMENU(number as *mut _)), None, None).unwrap()
    }
}

fn show(window: HWND) {
    WIZARD.with_borrow_mut(|wizard| {
        let wizard = wizard.as_mut().unwrap();
        for old in wizard.controls.drain(..) {
            // SAFETY: made by us, on this thread.
            unsafe { DestroyWindow(old) }.unwrap();
        }
        let mut add = |name, style, place, number| {
            let new = control(window, name, style, place, number);
            wizard.controls.push(new);
            new
        };
        add("Cancel", BS_PUSHBUTTON, (360, 200), CANCEL);
        match wizard.page {
            0 => {
                add("I &accept the agreement", BS_AUTORADIOBUTTON, (20, 60), ACCEPT);
                let refuse = add("I &do not accept the agreement", BS_AUTORADIOBUTTON, (20, 90), REFUSE);
                let next = add("&Next >", BS_PUSHBUTTON, (240, 200), NEXT);
                // SAFETY: both are ours.
                unsafe {
                    SendMessageW(refuse, BM_SETCHECK, Some(WPARAM(1)), None);
                    let _ = EnableWindow(next, false);
                }
            }
            1 => {
                add("&Install", BS_PUSHBUTTON, (240, 200), NEXT);
            }
            _ => {
                add("&Finish", BS_PUSHBUTTON, (240, 200), NEXT);
            }
        }
    });
}

unsafe extern "system" fn hear(window: HWND, message: u32, word: WPARAM, long: LPARAM) -> LRESULT {
    match (message, word.0 & 0xffff) {
        (WM_COMMAND, ACCEPT | REFUSE) => WIZARD.with_borrow(|wizard| {
            let controls = &wizard.as_ref().unwrap().controls;
            // SAFETY: both are ours.
            unsafe {
                let is_accepted = SendMessageW(controls[1], BM_GETCHECK, None, None).0 == 1;
                let _ = EnableWindow(controls[3], is_accepted);
            }
        }),
        (WM_COMMAND, NEXT) => {
            let (page, folder) = WIZARD.with_borrow_mut(|wizard| {
                let wizard = wizard.as_mut().unwrap();
                wizard.page += 1;
                (wizard.page, wizard.folder.clone())
            });
            if page == 2 {
                fs::create_dir_all(format!("{folder}\\RSTest_App")).unwrap();
                fs::write(format!("{folder}\\RSTest_App\\RSTest_installed.txt"), "installed by the wizard").unwrap();
            }
            if page == 3 {
                // SAFETY: ours, on this thread.
                unsafe { DestroyWindow(window) }.unwrap();
            } else {
                show(window);
            }
        }
        (WM_COMMAND, CANCEL) => std::process::exit(2),
        // SAFETY: only ends the loop below.
        (WM_DESTROY, _) => unsafe { PostQuitMessage(0) },
        // SAFETY: hands on what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, word, long) },
    }
    LRESULT(0)
}

pub fn run(folder: &str) {
    // Nobody may ever press the buttons.
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(40));
        std::process::exit(3);
    });
    WIZARD.set(Some(Wizard { folder: folder.to_owned(), page: 0, controls: vec![] }));
    // SAFETY: a plain window, whose class and texts live as long as the program.
    unsafe {
        let class = WNDCLASSW { lpfnWndProc: Some(hear), hInstance: GetModuleHandleW(PCWSTR::null()).unwrap().into(), lpszClassName: w!("RSTest_Wizard"), hbrBackground: windows::Win32::Graphics::Gdi::HBRUSH(16 as *mut _), ..Default::default() };
        assert_ne!(RegisterClassW(&raw const class), 0);
        let window = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, class.lpszClassName, w!("RSTest Setup"), WS_OVERLAPPEDWINDOW, -4000, 100, 500, 300, None, None, None, None).unwrap();
        show(window);
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}
