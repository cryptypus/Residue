//! Everything the probe should notice, done in a way that changes nothing outside of the test. The clipboard, the
//! screen and the keys of the person are never read: only a made-up format, one pixel, and this thread's own keys.

use std::{env, ffi::c_void, fs, os::windows::{io::AsRawHandle, process::CommandExt}, process::{Command, Stdio}, ptr, thread, time::{Duration, Instant}};

use residue_platform::{registry, tasks::{self, Task}};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, LPARAM, LRESULT, WPARAM},
        Graphics::Gdi::{BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDC, ReleaseDC, SRCCOPY, SelectObject},
        Networking::WinSock::{ADDRINFOW, FreeAddrInfoW, GetAddrInfoW, WSADATA, WSAStartup},
        Storage::FileSystem::PIPE_ACCESS_DUPLEX,
        Security::Cryptography::{BCRYPT_ALG_HANDLE, BCRYPT_AES_ALGORITHM, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS, BCryptCloseAlgorithmProvider, BCryptOpenAlgorithmProvider, CRYPT_INTEGER_BLOB, CryptProtectData},
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW},
            Diagnostics::Debug::WriteProcessMemory,
            Pipes::{CreateNamedPipeW, PIPE_TYPE_BYTE},
            Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_READWRITE, VirtualAlloc, VirtualAllocEx, VirtualFree, VirtualProtect},
            Services::{CloseServiceHandle, OpenSCManagerW, OpenServiceW, SC_MANAGER_CONNECT, SERVICE_QUERY_STATUS},
            SystemServices::DLL_PROCESS_ATTACH,
            TaskScheduler::{ITaskService, TaskScheduler},
            Threading::GetCurrentThreadId,
        },
        UI::WindowsAndMessaging::{CallNextHookEx, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD},
    },
    core::{PCWSTR, w},
};

/// Several of these can run at once.
fn key() -> String {
    format!(r"HKCU\Software\RSTest_Calls_{}", std::process::id())
}

/// Runs before `main`, even before the program's own first instruction. Something that only looks later would miss it.
#[unsafe(link_section = ".CRT$XLB")]
#[used]
static FIRST: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) = first;

unsafe extern "system" fn first(_: *mut c_void, reason: u32, _: *mut c_void) {
    if reason == DLL_PROCESS_ATTACH
        && let Some(folder) = env::args().nth(2).filter(|folder| folder.contains("RSTest_") && env::args().nth(1).as_deref() == Some("calls"))
    {
        let _ = fs::write(format!("{folder}\\RSTest_first.txt"), "first");
    }
}

unsafe extern "system" fn no_key(code: i32, key: WPARAM, more: LPARAM) -> LRESULT {
    // SAFETY: handed on as it came.
    unsafe { CallNextHookEx(None, code, key, more) }
}

/// Room for code that is only written while it runs, as packed programs have it.
#[unsafe(link_section = ".pack")]
static mut PACKED: [u8; 5 * 4096] = [0x11; 5 * 4096];

const fn hidden<const SIZE: usize>(mut text: [u8; SIZE]) -> [u8; SIZE] {
    let mut at = 0;
    while at < SIZE {
        text[at] ^= 0x55;
        at += 1;
    }
    text
}

/// Does what packed programs do, with things that are harmless: a few instructions, a library of Windows that is never
/// started, and an address that leads nowhere.
pub fn unpack(folder: &str) {
    // mov eax, 42; ret. The same for 32 and 64 bits.
    const CODE: [u8; 6] = [0xb8, 42, 0, 0, 0, 0xc3];
    let word = |bytes: &[u8], at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let mut before = Default::default();
    // SAFETY: only memory that was made here, and a part of our own that nothing else uses.
    unsafe {
        let page = VirtualAlloc(None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        ptr::copy_nonoverlapping(CODE.as_ptr(), page.cast(), CODE.len());
        VirtualProtect(page, 4096, PAGE_EXECUTE_READ, &raw mut before).unwrap();
        assert_eq!(std::mem::transmute::<*mut c_void, extern "C" fn() -> i32>(page)(), 42);

        let own = (&raw mut PACKED).cast::<u8>();
        VirtualProtect(own.cast(), 5 * 4096, PAGE_EXECUTE_READWRITE, &raw mut before).unwrap();
        for part in 0..5 {
            ptr::copy_nonoverlapping(CODE.as_ptr(), own.add(part * 4096), CODE.len());
        }
        assert_eq!(std::mem::transmute::<*mut u8, extern "C" fn() -> i32>(own.add(4096))(), 42);

        // The way Windows would lay it out.
        let library = fs::read(format!("{}\\version.dll", if cfg!(target_pointer_width = "64") { r"C:\Windows\System32" } else { r"C:\Windows\SysWOW64" })).unwrap();
        let header = word(&library, 0x3c);
        let sections = header + 24 + (word(&library, header + 20) & 0xffff);
        let there = VirtualAlloc(None, word(&library, header + 80), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).cast::<u8>();
        ptr::copy_nonoverlapping(library.as_ptr(), there, word(&library, header + 84));
        for section in (0..word(&library, header + 6) & 0xffff).map(|index| sections + index * 40) {
            let size = word(&library, section + 8).min(word(&library, section + 16));
            ptr::copy_nonoverlapping(library[word(&library, section + 20)..].as_ptr(), there.add(word(&library, section + 12)), size);
        }
        VirtualProtect(there.cast(), word(&library, header + 80), PAGE_EXECUTE_READ, &raw mut before).unwrap();
    }
    // Neither of the two is in the file like this.
    static HIDDEN: &[u8] = &hidden(*b"https://unpacked.residue.example/RSTest_gate?token=RSTest_secret_token");
    let text: Vec<u8> = std::hint::black_box(HIDDEN).iter().map(|byte| byte ^ 0x55).collect();
    let inlay = std::hint::black_box(fs::read(env::current_exe().unwrap().with_file_name("RSTest_inlay.bin")).unwrap_or_default());
    fs::write(format!("{folder}\\RSTest_unpacked.txt"), format!("{} {}", text.len(), inlay.len())).unwrap();
    // Freed memory is written over at once.
    std::mem::forget((text, inlay));
}

pub fn one_of_each(folder: &str) {
    let (file, moved) = (format!("{folder}\\RSTest_notes.txt"), format!("{folder}\\RSTest_moved.txt"));
    fs::write(&file, vec![b'a'; 5000]).unwrap();
    assert_eq!(fs::read(&file).unwrap().len(), 5000);
    fs::rename(&file, &moved).unwrap();
    fs::remove_file(&moved).unwrap();
    registry::put(&key(), "RSTest_Value", &registry::text_data("RSTest_secret_content")).unwrap();
    registry::look(&key()).unwrap();
    registry::remove_value(&key(), "RSTest_Value").unwrap();
    registry::remove_empty_key(&key()).unwrap();
    let mut other = Command::new(env::current_exe().unwrap()).arg("wait").creation_flags(0x0800_0000).spawn().unwrap();
    // SAFETY: only our own memory and our own child, and everything is given back.
    unsafe {
        let page = VirtualAlloc(None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        let mut before = Default::default();
        VirtualProtect(page, 4096, PAGE_EXECUTE_READ, &raw mut before).unwrap();
        VirtualFree(page, 0, MEM_RELEASE).unwrap();
        let child = HANDLE(other.as_raw_handle());
        let there = VirtualAllocEx(child, None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        WriteProcessMemory(child, there, c"harmless".as_ptr().cast(), 9, None).unwrap();
    }
    other.kill().unwrap();
    other.wait().unwrap();
    // SAFETY: each of these is used as described by Windows, and closed.
    unsafe {
        WSAStartup(0x202, &mut WSADATA::default());
        let mut found: *mut ADDRINFOW = ptr::null_mut();
        GetAddrInfoW(w!("localhost"), PCWSTR::null(), None, &raw mut found);
        FreeAddrInfoW(Some(found));

        if OpenClipboard(None).is_ok() {
            let _ = GetClipboardData(RegisterClipboardFormatW(w!("RSTest_Nothing")));
            // Another program can have taken it in the meantime.
            let _ = CloseClipboard();
        }
        let screen = GetDC(None);
        let (canvas, picture) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, 1, 1));
        SelectObject(canvas, picture.into());
        let _ = BitBlt(canvas, 0, 0, 1, 1, Some(screen), 0, 0, SRCCOPY);
        let _ = DeleteDC(canvas);
        let _ = DeleteObject(picture.into());
        ReleaseDC(None, screen);
        // Only for this thread, which has no window and gets no keys.
        if let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD, Some(no_key), None, GetCurrentThreadId()) {
            UnhookWindowsHookEx(hook).unwrap();
        }

        let mut algorithm = BCRYPT_ALG_HANDLE::default();
        BCryptOpenAlgorithmProvider(&raw mut algorithm, BCRYPT_AES_ALGORITHM, PCWSTR::null(), BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).ok().unwrap();
        BCryptCloseAlgorithmProvider(algorithm, 0).ok().unwrap();
        let mut plain = *b"harmless";
        let input = CRYPT_INTEGER_BLOB { cbData: 8, pbData: plain.as_mut_ptr() };
        CryptProtectData(&raw const input, PCWSTR::null(), None, None, None, 0, &mut CRYPT_INTEGER_BLOB::default()).unwrap();

        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        CoCreateInstance::<_, ITaskService>(&TaskScheduler, None, CLSCTX_ALL).unwrap();
        let manager = OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT).unwrap();
        // There is no such service.
        assert!(OpenServiceW(manager, w!("RSTest_NoSuchService"), SERVICE_QUERY_STATUS).is_err());
        CloseServiceHandle(manager).unwrap();
    }
    Command::new(env::current_exe().unwrap()).args(["child", folder, "--password=RSTest_secret_word"]).status().unwrap();
}

/// Opens, reads and closes on four threads. Prints the seconds.
pub fn many(folder: &str, count: usize) {
    // One file for each thread, or they mostly wait for each other.
    let files: Vec<String> = (0..4).map(|number| format!("{folder}\\RSTest_many{number}.txt")).collect();
    files.iter().for_each(|file| fs::write(file, "x").unwrap());
    let start = Instant::now();
    thread::scope(|scope| {
        for file in &files {
            scope.spawn(move || (0..count / 4).for_each(|_| assert_eq!(fs::read(file).unwrap(), b"x")));
        }
    });
    tell(folder, start);
}

/// Like an ordinary busy app: about a tenth of a millisecond of its own work between two files.
pub fn some(folder: &str, count: usize) {
    let file = format!("{folder}\\RSTest_many.txt");
    fs::write(&file, "x").unwrap();
    let start = Instant::now();
    for _ in 0..count {
        assert_eq!(fs::read(&file).unwrap(), b"x");
        let work = Instant::now();
        while work.elapsed().as_micros() < 100 {
            std::hint::spin_loop();
        }
    }
    tell(folder, start);
}

/// Also in a file, for when nobody can read the output.
fn tell(folder: &str, start: Instant) {
    let seconds = start.elapsed().as_secs_f64().to_string();
    fs::write(format!("{folder}\\RSTest_seconds.txt"), &seconds).unwrap();
    println!("{seconds}");
}

pub fn crash() {
    // SAFETY: it is not. That is the point: the test wants to see an app that crashes.
    unsafe { ptr::without_provenance_mut::<u8>(8).write_volatile(1) };
}

const PIPE: &str = r"\\.\pipe\RSTest_Pipe";

/// Two others go on with what this one begins: one started by the Task Scheduler, and a child.
pub fn hand_over(folder: &str) {
    const TASK: &str = r"\RSTest_Handed";
    let own = env::current_exe().unwrap();
    fs::write(format!("{folder}\\RSTest_shared.txt"), "for the other one").unwrap();
    let copy = format!("{folder}\\RSTest_Copy.exe");
    fs::copy(&own, &copy).unwrap();
    let quoted = |text: &str| text.replace('&', "&amp;");
    let definition = format!(
        r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType></Principal></Principals><Settings><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries></Settings><Actions Context="Author"><Exec><Command>{}</Command><Arguments>take "{}"</Arguments></Exec></Actions></Task>"#,
        quoted(&copy), quoted(folder)
    );
    tasks::create(&Task { path: TASK.into(), definition, rights: String::new() }).unwrap();
    thread::sleep(Duration::from_millis(500));
    Command::new("schtasks.exe").args(["/run", "/tn", TASK]).stdout(Stdio::null()).status().unwrap();
    // SAFETY: the name ends with a zero, and the pipe is closed.
    unsafe {
        let name: Vec<u16> = PIPE.encode_utf16().chain([0]).collect();
        // One for each of the two. They come at the same moment.
        let pipes = [0; 2].map(|_| CreateNamedPipeW(PCWSTR(name.as_ptr()), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE, 2, 256, 256, 0, None));
        Command::new(&own).args(["take", folder]).status().unwrap();
        pipes.into_iter().for_each(|pipe| CloseHandle(pipe).unwrap());
    }
    for _ in 0..50 {
        if fs::read_dir(folder).unwrap().flatten().filter(|file| file.file_name().to_string_lossy().starts_with("RSTest_taken")).count() == 2 {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    tasks::remove(TASK).unwrap();
}

/// Uses what the other one has left.
pub fn take(folder: &str) {
    thread::sleep(Duration::from_millis(1500));
    let text = fs::read(format!("{folder}\\RSTest_shared.txt")).unwrap();
    drop(fs::OpenOptions::new().read(true).write(true).open(PIPE));
    fs::write(format!("{folder}\\RSTest_taken_{}.txt", std::process::id()), text).unwrap();
}
