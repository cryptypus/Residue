//! Runs the isolated static-analysis worker process on macOS/Unix with open read-only file descriptors,
//! time limit, output limit, and automatic kill on drop/timeout.

use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::{io::AsRawFd, process::CommandExt},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub memory: usize,
    pub time: Duration,
    /// Bytes that it may say.
    pub output: usize,
}

/// Why it ended before it was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stopped {
    Time,
    Memory,
    Talked,
    /// With its exit code.
    Crashed(u32),
    /// It could not be started.
    Failed(String),
}

impl std::fmt::Display for Stopped {
    fn fmt(&self, to: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Time => to.write_str("It took too long and was stopped"),
            Self::Memory => to.write_str("It needed too much memory and was stopped"),
            Self::Talked => to.write_str("It had too much to say and was stopped"),
            Self::Crashed(code) => write!(to, "Reading it failed ({code:#x})"),
            Self::Failed(why) => write!(to, "The isolated reader could not be started: {why}"),
        }
    }
}

impl From<io::Error> for Stopped {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

/// Guard that terminates the child process if dropped before completion.
pub struct Leash(u32);

impl Leash {
    pub fn new(child: &Child) -> io::Result<Self> {
        Ok(Self(child.id()))
    }
}

impl Drop for Leash {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.0 as libc::pid_t, libc::SIGTERM);
        }
    }
}

/// Spawns `program` passing open file descriptors for `files` as numeric args, writes `input` to stdin,
/// and invokes `line` for every stdout line until exit or a limit is hit.
pub fn run(program: &Path, files: &[File], input: &[u8], limits: Limits, mut line: impl FnMut(&str)) -> Result<(), Stopped> {
    let fds: Vec<i32> = files.iter().map(AsRawFd::as_raw_fd).collect();
    let mut command = Command::new(program);
    for fd in &fds {
        command.arg(fd.to_string());
    }
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());

    // Clear FD_CLOEXEC only for the explicitly passed read-only file descriptors.
    // SAFETY: pre_exec only calls async-signal-safe libc::fcntl on the inherited fds.
    unsafe {
        let fds_copy = fds.clone();
        command.pre_exec(move || {
            for &fd in &fds_copy {
                let flags = libc::fcntl(fd, libc::F_GETFD);
                if flags < 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::fcntl(fd, libc::F_SETFD, flags & !libc::FD_CLOEXEC) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }

    let mut child = command.spawn().map_err(|e| Stopped::Failed(e.to_string()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let data = input.to_vec();
        thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
    }

    let stdout = child.stdout.take().ok_or_else(|| Stopped::Failed("stdout unavailable".into()))?;
    let (tx, rx) = mpsc::channel::<io::Result<String>>();
    let max_output = limits.output;

    let reader = thread::spawn(move || {
        let mut buffered = BufReader::new(stdout);
        let mut total = 0usize;
        loop {
            let mut buf = Vec::new();
            match buffered.by_ref().take((max_output.saturating_sub(total) + 1) as u64).read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    total += n;
                    if total > max_output {
                        let _ = tx.send(Err(io::Error::new(io::ErrorKind::InvalidData, "output limit")));
                        break;
                    }
                    let text = String::from_utf8_lossy(&buf).trim_end_matches(['\r', '\n']).to_owned();
                    if tx.send(Ok(text)).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    let _ = tx.send(Err(e));
                    break;
                }
            }
        }
    });

    let started = Instant::now();
    let mut stopped = None;
    loop {
        let elapsed = started.elapsed();
        if elapsed >= limits.time {
            stopped = Some(Stopped::Time);
            break;
        }
        let remain = limits.time - elapsed;
        match rx.recv_timeout(remain.min(Duration::from_millis(250))) {
            Ok(Ok(text)) => line(&text),
            Ok(Err(e)) if e.kind() == io::ErrorKind::InvalidData => {
                stopped = Some(Stopped::Talked);
                break;
            }
            Ok(Err(_)) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }

    if let Some(reason) = stopped {
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        return Err(reason);
    }

    let status = child.wait().map_err(|e| Stopped::Failed(e.to_string()))?;
    let _ = reader.join();
    if status.success() {
        Ok(())
    } else {
        Err(Stopped::Crashed(status.code().unwrap_or(1) as u32))
    }
}
