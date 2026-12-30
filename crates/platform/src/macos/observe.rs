//! Bounded open-file/socket snapshots from macOS's libproc-backed lsof.
use std::{collections::HashSet, io::{self, Read}, process::{Command, Stdio}, thread, time::{Duration, Instant}};
use residue_core::steps::{Action, Step};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Descriptor {
    pub pid: u32, pub fd: String, pub kind: String, pub name: String,
    pub protocol: String, pub state: String,
}
impl Descriptor {
    pub fn observation(&self) -> Option<Step> {
        let action = match self.kind.as_str() {
            "REG" | "DIR" => Action::OpenedFile,
            "IPv4" | "IPv6" if self.state == "LISTEN" => Action::Listened,
            "IPv4" | "IPv6" if self.name.contains("->") => Action::Connected,
            _ => return None,
        };
        Some(Step { note: format!("Observed open descriptor {} in snapshot; {} {}. This is not a captured operation or its timestamp.", self.fd, self.protocol, self.state), ..Step::new(action, &self.name) })
    }
}

pub fn snapshot(pids: &[u32]) -> io::Result<HashSet<Descriptor>> {
    if pids.is_empty() { return Ok(HashSet::new()); }
    let mut found = HashSet::new();
    // Bound command-line size and subprocess duration.
    for batch in pids.chunks(256) {
        let ids = batch.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        let mut child = Command::new("/usr/sbin/lsof")
            .args(["-nP", "-a", "-p", &ids, "-F0pftnPT"])
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let stdout = child.stdout.take().ok_or_else(|| io::Error::other("lsof stdout missing"))?;
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes).map(|_| bytes)
        });
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if started.elapsed() < Duration::from_secs(2) => thread::sleep(Duration::from_millis(10)),
                result => {
                    let _ = child.kill(); let _ = child.wait();
                    break Err(result.err().unwrap_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Open-file snapshot timed out")));
                }
            }
        };
        let bytes = reader.join().map_err(|_| io::Error::other("Open-file reader failed"))??;
        let status = status?;
        if bytes.len() > 8 * 1024 * 1024 { return Err(io::Error::other("Open-file snapshot exceeded 8 MiB")); }
        // lsof returns 1 when ANY selected PID has disappeared; retain the valid
        // records for the remaining processes rather than dropping the whole batch.
        if !status.success() && status.code() != Some(1) {
            return Err(io::Error::other("macOS could not inspect the selected processes' descriptors"));
        }
        found.extend(parse(&bytes).into_iter().filter(|d| batch.contains(&d.pid)));
    }
    Ok(found)
}

fn parse(bytes: &[u8]) -> HashSet<Descriptor> {
    let mut found = HashSet::new();
    let mut pid = 0;
    let mut current: Option<Descriptor> = None;
    for raw in bytes.split(|byte| *byte == 0) {
        let raw = raw.strip_prefix(b"\n").unwrap_or(raw);
        let Some((&tag, value)) = raw.split_first() else { continue };
        let value = String::from_utf8_lossy(value).into_owned();
        if tag == b'p' || tag == b'f' {
            if let Some(item) = current.take() {
                if item.pid != 0 && !item.name.is_empty() && item.fd.chars().all(|c| c.is_ascii_digit()) { found.insert(item); }
            }
        }
        match tag {
            b'p' => pid = value.parse().unwrap_or(0),
            b'f' => current = Some(Descriptor { pid, fd: value, kind: String::new(), name: String::new(), protocol: String::new(), state: String::new() }),
            _ => if let Some(item) = &mut current {
                match tag { b't' => item.kind = value, b'n' => item.name = value, b'P' => item.protocol = value,
                    b'T' => if let Some(state) = value.strip_prefix("ST=") { item.state = state.into(); }, _ => {} }
            },
        }
    }
    if let Some(item) = current {
        if item.pid != 0 && !item.name.is_empty() && item.fd.chars().all(|c| c.is_ascii_digit()) { found.insert(item); }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nul_fields_keep_names_and_socket_states() {
        let items = parse(b"p42\0\nf3\0tREG\0n/tmp/a file\nname\0\nf4\0tIPv6\0PTCP\0n[::1]:12->[::1]:34\0TST=ESTABLISHED\0\nf5\0tIPv4\0PTCP\0n*:80\0TST=LISTEN\0\nf6\0tIPv4\0PUDP\0n*:90\0\n");
        assert_eq!(items.len(), 4);
        assert!(items.iter().any(|d| d.name == "/tmp/a file\nname"));
        assert_eq!(items.iter().find(|d| d.fd == "4").unwrap().observation().unwrap().action, Action::Connected);
        assert_eq!(items.iter().find(|d| d.fd == "5").unwrap().observation().unwrap().action, Action::Listened);
        assert!(items.iter().find(|d| d.fd == "6").unwrap().observation().is_none());
    }
    #[test]
    fn observes_own_file_and_listener() {
        let path = std::env::temp_dir().join(format!("RSTest_Descriptors_{}", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // A vanished PID must not discard valid results for the live process.
        let result = snapshot(&[std::process::id(), i32::MAX as u32]);
        drop(file); std::fs::remove_file(&path).unwrap();
        let items = result.unwrap();
        assert!(items.iter().any(|d| d.name.ends_with(path.file_name().unwrap().to_str().unwrap())));
        assert!(items.iter().any(|d| d.state == "LISTEN" && d.name.ends_with(&format!(":{port}"))));
        assert!(snapshot(&[]).unwrap().is_empty());
    }
}
