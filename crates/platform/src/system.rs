//! Rights, and the few Windows programs that Residue opens.

use std::{env, ffi::c_void, io::{self, BufRead, BufReader, Read, Write}, os::windows::process::CommandExt, process::{Command, Stdio}, sync::mpsc::RecvTimeoutError, time::{Duration, Instant}};

use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE, LPARAM, SYSTEMTIME, WPARAM},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::{SystemInformation::SetSystemTime, Threading::{GetCurrentProcess, OpenProcessToken}, Time::FileTimeToSystemTime},
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_SHOWNORMAL, SendMessageTimeoutW, WM_SETTINGCHANGE}},
    },
    core::{HSTRING, w},
};

pub fn is_administrator() -> bool {
    let mut token = HANDLE::default();
    let mut elevation = TOKEN_ELEVATION::default();
    let mut size = 0;
    // SAFETY: the token is closed below, and the buffer has exactly the size that is passed along.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).is_err() {
            return false;
        }
        let answer = GetTokenInformation(token, TokenElevation, Some((&raw mut elevation).cast::<c_void>()), size_of::<TOKEN_ELEVATION>() as u32, &raw mut size);
        let _ = CloseHandle(token);
        answer.is_ok() && elevation.TokenIsElevated != 0
    }
}

/// Starts this program again after the prompt of Windows. An error means that the person said no.
/// `file` is what to go on with, such as `("--watch", program)`.
pub fn start_as_administrator(file: Option<(&str, &str)>) -> io::Result<()> {
    let program = HSTRING::from(env::current_exe()?.as_os_str());
    // No file name on Windows contains a quote. Something that does is not a file.
    let words = HSTRING::from(file.filter(|(_, file)| !file.contains('"')).map(|(option, file)| format!("{option} \"{file}\"")).unwrap_or_default());
    // SAFETY: all texts outlive the call.
    let answer = unsafe { ShellExecuteW(None, w!("runas"), &program, &words, None, SW_SHOWNORMAL) };
    if answer.0 as usize > 32 { Ok(()) } else { Err(io::Error::from(io::ErrorKind::PermissionDenied)) }
}

fn explorer() -> Command {
    Command::new(format!(r"{}\explorer.exe", env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into())))
}

/// Shows a file in its folder. It is never opened.
pub fn show(path: &str) -> io::Result<()> {
    explorer().arg("/select,").arg(path).spawn().map(drop)
}

/// The list of installed apps, where a program can be uninstalled.
pub fn open_installed_apps() -> io::Result<()> {
    explorer().arg("ms-settings:appsfeatures").spawn().map(drop)
}

/// Browsers mark what they download. Windows asks before such a file is opened.
pub fn is_from_outside(file: &str) -> bool {
    std::fs::read_to_string(format!("{file}:Zone.Identifier")).is_ok_and(|mark| mark.lines().filter_map(|line| line.trim().strip_prefix("ZoneId=")).any(|zone| zone.trim().parse().map_or(true, |zone: u32| zone >= 3)))
}

/// Starts a program with the prompt for administrators if it asks for one. Used for uninstallers only.
pub fn run(program: &str, arguments: &str) -> io::Result<()> {
    // SAFETY: all texts outlive the call.
    let answer = unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(program), &HSTRING::from(arguments), None, SW_SHOWNORMAL) };
    if answer.0 as usize > 32 { Ok(()) } else { Err(io::Error::last_os_error()) }
}

/// Memory that programs can still use, in bytes.
pub fn free_memory() -> Option<u64> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut state = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the structure says its own size.
    unsafe { GlobalMemoryStatusEx(&raw mut state) }.ok()?;
    Some(state.ullAvailPhys)
}

/// How long the processor and the first disk have done nothing, and how long they could have. In steps of 100 nanoseconds.
fn rest() -> Option<[(i64, i64); 2]> {
    use windows::{
        Win32::{
            Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
            System::{IO::DeviceIoControl, Ioctl::{DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE}, Threading::GetSystemTimes},
        },
        core::Owned,
    };
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the places are ours.
    unsafe { GetSystemTimes(Some(&raw mut idle), Some(&raw mut kernel), Some(&raw mut user)) }.ok()?;
    let whole = |time: FILETIME| i64::from(time.dwHighDateTime) << 32 | i64::from(time.dwLowDateTime);
    let mut disk = DISK_PERFORMANCE::default();
    // SAFETY: only its counters are asked for, and the place for them is as large as said.
    unsafe {
        let device = Owned::new(CreateFileW(w!(r"\\.\PhysicalDrive0"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?);
        DeviceIoControl(*device, IOCTL_DISK_PERFORMANCE, None, 0, Some((&raw mut disk).cast()), size_of::<DISK_PERFORMANCE>() as u32, Some(&mut 0), None).ok()?;
    }
    // The time of the kernel has the idle time in it.
    Some([(whole(idle), whole(kernel) + whole(user)), (disk.IdleTime, disk.QueryTime)])
}

/// How busy Windows was in the last seconds, in percent, and how long it has been calm.
#[derive(Debug, Clone, Copy)]
pub struct Load {
    pub processor: u8,
    pub disk: u8,
    pub calm: Duration,
}

/// Waits until Windows has had nothing to do for `calm`, but not longer than `patience`. Tells whether it came to that, and `tell` how it is until then.
pub fn wait_for_calm(calm: Duration, patience: Duration, mut tell: impl FnMut(Load)) -> bool {
    const STEP: Duration = Duration::from_secs(5);
    let (begun, mut since, mut before) = (Instant::now(), Instant::now(), rest());
    while begun.elapsed() < patience {
        std::thread::sleep(STEP.min(calm));
        let now = rest();
        let busy = before.zip(now).map_or([100, 100], |(before, now)| [0, 1].map(|part| {
            let (idle, all) = (now[part].0 - before[part].0, now[part].1 - before[part].1);
            if all > 0 { 100 - (idle * 100 / all).clamp(0, 100) } else { 100 }
        }));
        let is_calm = busy.iter().all(|busy| *busy <= 20);
        before = now;
        if !is_calm {
            since = Instant::now();
        }
        tell(Load { processor: busy[0] as u8, disk: busy[1] as u8, calm: since.elapsed() });
        if is_calm && since.elapsed() >= calm {
            return true;
        }
    }
    false
}

/// Sets the clock. Only for the sandbox, whose clock stood still.
pub fn set_clock(seconds: u64) -> io::Result<()> {
    // Between 1601 and 1970.
    let parts = (seconds + 11_644_473_600) * 10_000_000;
    let time = FILETIME { dwLowDateTime: parts as u32, dwHighDateTime: (parts >> 32) as u32 };
    let mut parts = SYSTEMTIME::default();
    // SAFETY: both structures are ours.
    unsafe { FileTimeToSystemTime(&raw const time, &raw mut parts).and_then(|()| SetSystemTime(&raw const parts)) }.map_err(io::Error::from)
}

/// A Windows program without a window. It gets `input`, and `hear` gets every line it says. The answer is what it complained about, if it failed.
pub fn quietly(command: &mut Command, input: &str, patience: Duration, mut hear: impl FnMut(&str)) -> io::Result<()> {
    const NO_WINDOW: u32 = 0x0800_0000;
    let mut child = command.creation_flags(NO_WINDOW).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let since = Instant::now();
    std::thread::scope(|scope| {
        scope.spawn(move || stdin.map(|mut pipe| pipe.write_all(input.as_bytes())));
        let complaint = scope.spawn(move || {
            let mut bytes = Vec::new();
            let _ = stderr.map(|pipe| pipe.take(1 << 20).read_to_end(&mut bytes));
            String::from_utf8_lossy(&bytes).into_owned()
        });
        let (sender, lines) = std::sync::mpsc::channel();
        scope.spawn(move || {
            for line in BufReader::new(stdout?).lines() {
                sender.send(line.unwrap_or_default()).ok()?;
            }
            Some(())
        });
        let mut is_late = false;
        loop {
            match lines.recv_timeout(patience.saturating_sub(since.elapsed())) {
                Ok(line) => hear(line.trim()),
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    is_late = true;
                    child.kill()?;
                    break;
                }
            }
        }
        let is_fine = child.wait()?.success();
        let complaint = complaint.join().unwrap_or_default();
        match complaint.lines().find(|line| !line.trim().is_empty()) {
            _ if is_late => Err(io::Error::from(io::ErrorKind::TimedOut)),
            _ if is_fine => Ok(()),
            Some(line) => Err(io::Error::other(line.trim().to_owned())),
            None => Err(io::Error::other("A program of Windows failed")),
        }
    })
}

/// PowerShell with a script of ours. Words for it go in as variables, so that none of them can become a command.
pub fn script(text: &str, variables: &[(&str, &str)], patience: Duration, hear: impl FnMut(&str)) -> io::Result<()> {
    let windows = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut command = Command::new(format!(r"{windows}\System32\WindowsPowerShell\v1.0\powershell.exe"));
    // Modules only from Windows. Anybody could put one into the person's own folder.
    command.env("PSModulePath", format!(r"{windows}\System32\WindowsPowerShell\v1.0\Modules")).envs(variables.iter().copied());
    command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", "try { [Console]::OutputEncoding = [Text.Encoding]::UTF8; & ([scriptblock]::Create([Console]::In.ReadToEnd())) } catch { [Console]::Error.WriteLine($_.Exception.Message); exit 1 }"]);
    quietly(&mut command, text, patience, hear)
}

/// Ends processes that are still running after a sandbox run, so their files can be read.
pub fn end_processes(ids: &[u32]) {
    use windows::{
        Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject},
        core::Owned,
    };
    let handles: Vec<Owned<HANDLE>> = ids.iter().filter(|&&id| id != 0 && id != std::process::id()).filter_map(|&id| {
        // SAFETY: the handle is closed by `Owned`.
        unsafe { OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id).ok().map(|handle| Owned::new(handle)) }
    }).collect();
    for handle in &handles {
        // SAFETY: `handle` has `PROCESS_TERMINATE`.
        let _ = unsafe { TerminateProcess(**handle, 0) };
    }
    for handle in &handles {
        // SAFETY: `handle` has `PROCESS_SYNCHRONIZE`.
        unsafe { WaitForSingleObject(**handle, 2000) };
    }
}

/// Tells running programs that the PATH is another one now.
pub fn path_has_changed() {
    // SAFETY: the text is part of the program. A window that does not answer is skipped after a second.
    unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("Environment").as_ptr() as isize), SMTO_ABORTIFHUNG, 1000, None) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_is_counted_and_waiting_for_it_ends() {
        let before = rest().unwrap();
        std::thread::sleep(Duration::from_millis(500));
        for ((idle, all), (idle_then, all_then)) in rest().unwrap().into_iter().zip(before) {
            let (idle, all) = (idle - idle_then, all - all_then);
            // The clocks of Windows are only read now and then.
            assert!(all > 0 && idle >= 0 && idle <= all + all / 5, "{idle} of {all}");
        }
        let begun = Instant::now();
        assert!(!wait_for_calm(Duration::from_secs(1), Duration::ZERO, |_| {}));
        let mut said = vec![];
        wait_for_calm(Duration::from_millis(200), Duration::from_secs(1), |load| said.push(load));
        assert!(!said.is_empty() && said.iter().all(|load| load.processor <= 100 && load.disk <= 100), "{said:?}");
        assert!(begun.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn ending_a_process_stops_it() {
        let windows = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let mut child = Command::new(format!(r"{windows}\System32\cmd.exe")).args(["/c", "ping -n 30 127.0.0.1 >nul"]).creation_flags(0x0800_0000).spawn().unwrap();
        end_processes(&[child.id()]);
        assert!(child.wait().is_ok());
    }
}
