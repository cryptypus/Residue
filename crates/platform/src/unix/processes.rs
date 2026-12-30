//! Process listing on macOS/Unix using `ps`.

use std::{collections::HashSet, env, io, process::Command};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    pub parent: u32,
    pub name: String,
    pub path: Option<String>,
}

pub fn all() -> io::Result<Vec<Process>> {
    let output = Command::new("/bin/ps")
        .args(["-axo", "pid=,ppid=,comm="])
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).into_owned()));
    }
    Ok(parse_processes(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_processes(text: &str) -> Vec<Process> {
    let mut found = Vec::new();
    for line in text.lines() {
        let Some((pid, rest)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let Some((ppid, comm)) = rest.trim_start().split_once(char::is_whitespace) else {
            continue;
        };
        let (Ok(id), Ok(parent)) = (pid.trim().parse::<u32>(), ppid.trim().parse::<u32>()) else {
            continue;
        };
        let comm = comm.trim();
        let path = if comm.starts_with('/') { Some(comm.to_owned()) } else { None };
        let name = comm.rsplit('/').next().unwrap_or(comm).to_owned();
        found.push(Process { id, parent, name, path });
    }
    found
}

pub fn named(names: &[String]) -> io::Result<Vec<Process>> {
    let wanted: HashSet<String> = names.iter().map(|n| n.to_lowercase()).collect();
    Ok(all()?.into_iter().filter(|p| wanted.contains(&p.name.to_lowercase())).collect())
}

pub fn path_of(id: u32) -> Option<String> {
    let output = Command::new("/bin/ps")
        .args(["-p", &id.to_string(), "-o", "comm="])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

pub fn children(of: u32) -> io::Result<Vec<Process>> {
    Ok(all()?.into_iter().filter(|p| p.parent == of).collect())
}

pub struct Held(u32);

impl Held {
    pub fn open(id: u32) -> Option<Self> {
        Some(Self(id))
    }

    pub fn exit(&self) -> Option<u32> {
        let alive = unsafe { libc::kill(self.0 as libc::pid_t, 0) } == 0;
        if alive { None } else { Some(0) }
    }
}

pub fn family(of: &[u32], all: &[Process]) -> Vec<u32> {
    let mut kept: HashSet<u32> = of.iter().copied().collect();
    let mut changed = true;
    while changed {
        changed = false;
        for proc in all {
            if kept.contains(&proc.parent) && kept.insert(proc.id) {
                changed = true;
            }
        }
    }
    kept.into_iter().collect()
}

pub fn drives() -> Vec<(String, String)> {
    vec![("/".into(), "/".into())]
}

pub fn person() -> Option<String> {
    env::var("USER").or_else(|_| env::var("LOGNAME")).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padded_columns_preserve_paths_with_spaces() {
        let found = parse_processes("    42     1 /Applications/My App.app/Contents/MacOS/My App\n 12345    42 /usr/bin/test\ninvalid\n");
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].id, 42);
        assert_eq!(found[0].parent, 1);
        assert_eq!(found[0].name, "My App");
        assert_eq!(found[0].path.as_deref(), Some("/Applications/My App.app/Contents/MacOS/My App"));
        assert_eq!(found[1].parent, 42);
    }
}
