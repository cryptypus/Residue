//! "Analyze with Residue" and "Run in sandbox" when a file is clicked with the right button. Only for this person, and gone without a trace.

use std::{env, io};

use residue_core::guard::TEST_NAME;
use residue_platform::registry;

use crate::Setup;

/// A test build uses a key of its own, so it never replaces the one of an installed Residue.
fn key(setup: &Setup, entry: Entry) -> String {
    format!(r"{PLACE}\{}{}", if setup.only_tests { TEST_NAME } else { "" }, entry.about().0)
}

const PLACE: &str = r"HKCU\Software\Classes\*\shell";
#[cfg(windows)]
const PROGRAM: &str = "residue-app.exe";
#[cfg(not(windows))]
const PROGRAM: &str = "residue-app";

/// Whether a command starts Residue for this, from whatever folder. Entries of other programs are never ours, even with the same text.
fn starts_us(command: &str, option: &str) -> bool {
    let command = command.trim().to_lowercase();
    let Some((program, rest)) = command.strip_prefix('"').and_then(|rest| rest.split_once('"')) else { return false };
    program.rsplit(['\\', '/']).next() == Some(PROGRAM) && rest.split_whitespace().next() == Some(option)
}

/// The entry, and what an older or moved Residue left there for the same thing. A test build sees only test entries.
fn ours(setup: &Setup, entry: Entry) -> io::Result<Vec<String>> {
    let own = key(setup, entry);
    let names = registry::look(PLACE)?.map(|(_, names)| names).unwrap_or_default();
    Ok(names
        .into_iter()
        .filter(|name| !setup.only_tests || name.starts_with(TEST_NAME))
        .map(|name| format!(r"{PLACE}\{name}"))
        .filter(|key| key.eq_ignore_ascii_case(&own) || registry::raw_text(&format!(r"{key}\command"), "").is_some_and(|command| starts_us(&command, entry.about().2)))
        .collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Entry {
    Analyze,
    /// Only opens the window for it. Nothing runs before somebody says so there.
    Sandbox,
}

impl Entry {
    /// Its key, its text and what the app is started with.
    fn about(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Analyze => ("Residue", "Analyze with Residue", "--analyze"),
            Self::Sandbox => ("ResidueSandbox", "Run in sandbox", "--sandbox"),
        }
    }
}

pub fn is_on(setup: &Setup, entry: Entry) -> bool {
    ours(setup, entry).is_ok_and(|keys| !keys.is_empty())
}

/// What is there already is replaced, so nothing is in the menu twice.
pub fn set(setup: &Setup, entry: Entry, on: bool) -> io::Result<()> {
    let (own, (_, text, option)) = (key(setup, entry), entry.about());
    if on {
        let program = env::current_exe()?.to_string_lossy().into_owned();
        registry::put(&own, "", &registry::text_data(text))?;
        registry::put(&own, "Icon", &registry::text_data(&format!("\"{program}\",0")))?;
        registry::put(&format!(r"{own}\command"), "", &registry::text_data(&format!("\"{program}\" {option} \"%1\"")))?;
    }
    for old in ours(setup, entry)? {
        if !on || !old.eq_ignore_ascii_case(&own) {
            remove(&old)?;
        }
    }
    Ok(())
}

fn remove(entry: &str) -> io::Result<()> {
    for key in [format!(r"{entry}\command"), entry.to_owned()] {
        if let Some((values, _)) = registry::look(&key)? {
            for value in values {
                registry::remove_value(&key, &value.name)?;
            }
            registry::remove_empty_key(&key)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_residue_itself_is_ours() {
        assert!(starts_us(r#""D:\Old\Residue-App.exe" --analyze "%1""#, "--analyze"));
        for other in [r#""D:\Old\residue-app.exe" --sandbox "%1""#, r#""C:\Fern\fern.exe" --analyze "%1""#, r#""C:\Fern\not-residue-app.exe" --analyze "%1""#, r#""C:\Fern\fern.exe" "C:\residue-app.exe" --analyze "%1""#, "", "\""] {
            assert!(!starts_us(other, "--analyze"), "{other}");
        }
    }
}
