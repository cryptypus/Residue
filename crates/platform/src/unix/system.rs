//! System utilities on macOS/Unix.

use std::{
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

pub fn is_administrator() -> bool {
    unsafe { libc::geteuid() == 0 }
}

pub fn start_as_administrator(file: Option<(&str, &str)>) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe()?;
        let escape_sh = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
        let mut cmd = escape_sh(&exe.to_string_lossy());
        if let Some((flag, path)) = file {
            cmd.push(' ');
            cmd.push_str(&escape_sh(flag));
            cmd.push(' ');
            cmd.push_str(&escape_sh(path));
        }
        // Launch detached so osascript returns immediately instead of blocking on the GUI.
        let shell = format!("nohup {cmd} >/dev/null 2>&1 &");
        let apple_escaped = shell.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!("do shell script \"{apple_escaped}\" with administrator privileges");
        let status = Command::new("/usr/bin/osascript").args(["-e", &script]).status()?;
        if status.success() {
            Ok(())
        } else {
            Err(io::Error::new(io::ErrorKind::PermissionDenied, "macOS did not allow restarting as administrator"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = file;
        Err(io::Error::new(io::ErrorKind::Unsupported, "Administrator relaunch is only implemented on Windows and macOS"))
    }
}

/// Reveals a file or folder in Finder on macOS.
pub fn show(path: &str) -> io::Result<()> {
    let p = Path::new(path);
    #[cfg(target_os = "macos")]
    {
        let mut cmd = Command::new("/usr/bin/open");
        if p.is_file() {
            cmd.arg("-R").arg(p);
        } else {
            cmd.arg(p);
        }
        cmd.spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = p;
        Err(io::Error::new(io::ErrorKind::Unsupported, "show is only implemented on macOS and Windows"))
    }
}

pub fn open_installed_apps() -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/open").arg("/Applications").spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err(io::Error::new(io::ErrorKind::Unsupported, "Not supported on this platform"))
    }
}

pub fn is_from_outside(file: &str) -> bool {
    #[cfg(target_os = "macos")]
    {
        Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine", file])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = file;
        false
    }
}

pub fn run(program: &str, arguments: &str) -> io::Result<()> {
    let mut cmd = Command::new(program);
    if !arguments.trim().is_empty() {
        cmd.args(arguments.split_whitespace());
    }
    cmd.spawn()?;
    Ok(())
}

pub fn free_memory() -> Option<u64> {
    #[cfg(target_os = "macos")]
    {
        let out = Command::new("/usr/sbin/sysctl").args(["-n", "hw.memsize"]).output().ok()?;
        let total: u64 = String::from_utf8_lossy(&out.stdout).trim().parse().ok()?;
        Some(total)
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Load {
    pub processor: u8,
    pub disk: u8,
    pub calm: Duration,
}

pub fn wait_for_calm(calm: Duration, _patience: Duration, mut tell: impl FnMut(Load)) -> bool {
    tell(Load { processor: 0, disk: 0, calm });
    true
}

pub fn set_clock(_seconds: u64) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Setting the system clock is only supported in the Windows sandbox guest"))
}

pub fn quietly(command: &mut Command, input: &str, patience: Duration, mut hear: impl FnMut(&str)) -> io::Result<()> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let stdout = child.stdout.take();
    let (tx, rx) = mpsc::channel::<String>();
    let reader = stdout.map(|out| {
        thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        })
    });
    let started = Instant::now();
    loop {
        if started.elapsed() >= patience {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(r) = reader { let _ = r.join(); }
            return Err(io::Error::new(io::ErrorKind::TimedOut, "Command timed out"));
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => hear(&line),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait()?;
    if let Some(r) = reader { let _ = r.join(); }
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!("Command exited with {status}")))
    }
}

pub fn script(_text: &str, _variables: &[(&str, &str)], _patience: Duration, mut _hear: impl FnMut(&str)) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "PowerShell sandbox scripts are only supported on Windows"))
}

pub fn end_processes(ids: &[u32]) {
    for &id in ids {
        unsafe {
            libc::kill(id as libc::pid_t, libc::SIGTERM);
        }
    }
}

pub fn path_has_changed() {}
