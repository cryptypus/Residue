//! Code signature verification on macOS using `codesign`.

use std::{path::Path, process::Command};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signature {
    Valid(String),
    Invalid,
    Unsigned,
    Unknown,
}

pub fn check(path: &str) -> Signature {
    if !Path::new(path).exists() {
        return Signature::Unknown;
    }
    #[cfg(target_os = "macos")]
    {
        let Ok(output) = Command::new("/usr/bin/codesign").args(["-dv", "--verbose=2", path]).output() else {
            return Signature::Unknown;
        };
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            if stderr.contains("code object is not signed") {
                return Signature::Unsigned;
            }
            return Signature::Invalid;
        }
        let authority = stderr
            .lines()
            .find_map(|line| line.strip_prefix("Authority="))
            .or_else(|| stderr.lines().find_map(|line| line.strip_prefix("Identifier=")))
            .unwrap_or("Signed");
        Signature::Valid(authority.trim().to_owned())
    }
    #[cfg(not(target_os = "macos"))]
    {
        Signature::Unknown
    }
}
