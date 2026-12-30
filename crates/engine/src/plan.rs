//! What is recorded, and how. The window offers one for every kind of program, and each part can be changed.

use std::io;
use std::path::Path;
#[cfg(windows)]
use std::{env, path::PathBuf};

use residue_core::{guard::TEST_NAME, path, steps::{Action, Group, Step}};
use residue_platform::{about, system};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::watching::Installer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Sort {
    Installer,
    App,
    Game,
    Script,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub sort: Sort,
    /// The PC is read before and after, so that everything new can be removed.
    pub compares: bool,
    /// The probe goes into the program. Without it only the events of Windows are heard.
    pub probe: bool,
    /// Looks into memory for unpacked code. Only with the probe.
    pub memory: bool,
    /// Also what is only opened and read.
    pub reads: bool,
    /// What is not written down.
    pub skips: Vec<Group>,
    pub words: String,
    /// It stops listening after so many seconds. 0 is never.
    pub seconds: u32,
    /// The window finishes the recording as soon as nothing runs any more.
    pub finishes: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Self { sort: Sort::App, compares: false, probe: true, memory: true, reads: true, skips: vec![], words: String::new(), seconds: 0, finishes: false }
    }
}

#[cfg(windows)]
pub const SCRIPTS: [&str; 10] = ["ps1", "bat", "cmd", "js", "jse", "vbs", "vbe", "wsf", "py", "pyw"];
#[cfg(not(windows))]
pub const SCRIPTS: [&str; 12] = ["sh", "bash", "zsh", "command", "py", "pyw", "js", "mjs", "rb", "pl", "applescript", "scpt"];

/// The program that is started for a file.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Start {
    pub(crate) program: String,
    pub(crate) words: String,
    pub(crate) process: String,
}

fn failed<T>(why: &str) -> io::Result<T> {
    Err(io::Error::other(why.to_owned()))
}

fn ending(file: &str) -> String {
    path::name(file).rsplit_once('.').map(|(_, ending)| ending.to_lowercase()).unwrap_or_default()
}

impl Plan {
    /// As it is kept with the recording. Arguments can hold a password.
    pub fn without_words(&self) -> Self {
        Self { words: String::new(), ..self.clone() }
    }

    /// Whether this belongs into the timeline. Processes always do, because everything else hangs on them.
    pub(crate) fn keeps(&self, step: &Step) -> bool {
        let group = step.action.group();
        group == Group::Processes || !self.skips.contains(&group) && (self.reads || !matches!(step.action, Action::OpenedFile | Action::ReadFile | Action::OpenedKey | Action::ReadValue))
    }

    /// Whether this belongs into the summary. A comparison needs to know who made which file and key.
    pub(crate) fn counts(&self, step: &Step) -> bool {
        self.keeps(step) || self.compares && matches!(step.action.group(), Group::Files | Group::Registry)
    }

    /// Whether the file can be started like this, before anything is read or written.
    pub fn check(&self, file: &str, only_tests: bool) -> io::Result<()> {
        self.start_of(file, only_tests).map(drop)
    }

    /// Checks the file and says how it is started. Nothing is started here.
    pub(crate) fn start_of(&self, file: &str, only_tests: bool) -> io::Result<Start> {
        if self.words.contains(['\0', '\r', '\n']) || self.words.len() > 4000 {
            return failed("These arguments cannot be used");
        }
        if self.sort == Sort::Installer {
            let installer = Installer::new(file, only_tests)?;
            if !self.words.is_empty() && ending(file) == "msi" {
                return failed("An .msi file takes no arguments here");
            }
            return Ok(Start { program: file.to_owned(), words: self.words.clone(), process: installer.process().to_owned() });
        }
        if !Path::new(file).is_absolute() || file.starts_with(r"\\") || !Path::new(file).is_file() {
            return failed("The file does not exist on this PC");
        }
        if only_tests && !path::name(file).starts_with(TEST_NAME) {
            return failed("Test build: only RSTest_ files can be started");
        }
        if self.sort != Sort::Script {
            #[cfg(windows)]
            return if ending(file) == "exe" { Ok(Start { program: file.to_owned(), words: self.words.clone(), process: path::name(file).to_owned() }) } else { failed("Only .exe files can be started like this") };
            #[cfg(not(windows))]
            return Ok(Start { program: file.to_owned(), words: self.words.clone(), process: path::name(file).to_owned() });
        }
        // Windows asks before it opens one from the internet. An interpreter would not.
        if system::is_from_outside(file) {
            return failed("This script is from the internet. Run it in the sandbox, or unblock it in its properties first");
        }
        let (program, words) = opener(file, &self.words)?;
        Ok(Start { process: path::name(&program).to_owned(), program, words })
    }
}

/// The interpreter of a script, and its words.
#[cfg(windows)]
fn opener(file: &str, words: &str) -> io::Result<(String, String)> {
    let system = |name: &str| format!(r"{}\System32\{name}", env::var("SystemRoot").unwrap_or_default());
    let (program, line) = match ending(file).as_str() {
        // Own scripts run. The policy of this PC still wins if somebody has set one.
        "ps1" => (system(r"WindowsPowerShell\v1.0\powershell.exe"), format!("-NoProfile -ExecutionPolicy RemoteSigned -File \"{file}\" {words}")),
        "bat" | "cmd" => {
            // The command processor would take these for something else, even in quotes.
            if file.contains('%') {
                return failed("The path of this script has a % in it");
            }
            (system("cmd.exe"), format!("/d /s /c \"\"{file}\" {words}\""))
        }
        "js" | "jse" | "vbs" | "vbe" | "wsf" => (system("wscript.exe"), format!("\"{file}\" {words}")),
        "py" | "pyw" => {
            let places = [env::var_os("SystemRoot").map(PathBuf::from), env::var_os("LOCALAPPDATA").map(|place| PathBuf::from(place).join(r"Programs\Python\Launcher"))];
            let Some(launcher) = places.into_iter().flatten().map(|place| place.join("py.exe")).find(|file| file.is_file()) else { return failed("Python is not installed") };
            (launcher.to_string_lossy().into_owned(), format!("\"{file}\" {words}"))
        }
        _ => return failed("This is not a script that Residue can start"),
    };
    Ok((program, line.trim_end().to_owned()))
}

/// The interpreter of a script on macOS/Unix, and its arguments.
#[cfg(not(windows))]
fn opener(file: &str, words: &str) -> io::Result<(String, String)> {
    let find_bin = |candidates: &[&str]| -> Option<String> {
        candidates.iter().find(|p| Path::new(p).is_file()).map(|p| (*p).to_owned())
    };
    let (program, line) = match ending(file).as_str() {
        "sh" | "command" => (find_bin(&["/bin/sh"]).unwrap_or_else(|| "/bin/sh".into()), format!("\"{file}\" {words}")),
        "bash" => (find_bin(&["/bin/bash", "/opt/homebrew/bin/bash", "/usr/local/bin/bash"]).unwrap_or_else(|| "/bin/bash".into()), format!("\"{file}\" {words}")),
        "zsh" => (find_bin(&["/bin/zsh", "/opt/homebrew/bin/zsh", "/usr/local/bin/zsh"]).unwrap_or_else(|| "/bin/zsh".into()), format!("\"{file}\" {words}")),
        "py" | "pyw" => {
            let Some(launcher) = find_bin(&["/opt/homebrew/bin/python3", "/usr/local/bin/python3", "/usr/bin/python3"]) else {
                return failed("Python 3 is not installed");
            };
            (launcher, format!("\"{file}\" {words}"))
        }
        "js" | "mjs" => {
            let Some(launcher) = find_bin(&["/opt/homebrew/bin/node", "/usr/local/bin/node", "/usr/bin/node"]) else {
                return failed("Node.js is not installed");
            };
            (launcher, format!("\"{file}\" {words}"))
        }
        "rb" => (find_bin(&["/opt/homebrew/bin/ruby", "/usr/local/bin/ruby", "/usr/bin/ruby"]).unwrap_or_else(|| "/usr/bin/ruby".into()), format!("\"{file}\" {words}")),
        "pl" => (find_bin(&["/opt/homebrew/bin/perl", "/usr/local/bin/perl", "/usr/bin/perl"]).unwrap_or_else(|| "/usr/bin/perl".into()), format!("\"{file}\" {words}")),
        "applescript" | "scpt" => (find_bin(&["/usr/bin/osascript"]).unwrap_or_else(|| "/usr/bin/osascript".into()), format!("\"{file}\" {words}")),
        _ => return failed("This is not a script that Residue can start"),
    };
    Ok((program, line.trim_end().to_owned()))
}

/// What a file most likely is. Only a suggestion.
pub fn guess(file: &str) -> Sort {
    const STORES: [&str; 8] = [r"\steamapps\common\", "/steamapps/common/", r"\epic games\", "/epic games/", r"\gog games\", r"\riot games\", r"\xboxgames\", r"\ubisoft game launcher\games\"];
    const PARTS: [&str; 6] = ["UnityPlayer.dll", "steam_api64.dll", "steam_api.dll", "EOSSDK-Win64-Shipping.dll", "GameAssembly.dll", "Engine\\Binaries"];
    let ending = ending(file);
    if SCRIPTS.contains(&ending.as_str()) {
        return Sort::Script;
    }
    let is_setup = |text: &str| ["setup", "install"].iter().any(|word| text.to_lowercase().contains(word));
    if matches!(ending.as_str(), "msi" | "dmg" | "pkg") || is_setup(path::name(file)) || about::description(file).is_some_and(|text| is_setup(&text)) {
        return Sort::Installer;
    }
    let is_game = STORES.iter().any(|store| file.to_lowercase().contains(store)) || Path::new(file).parent().is_some_and(|folder| PARTS.iter().any(|part| folder.join(part).exists()));
    if is_game { Sort::Game } else { Sort::App }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(action: Action) -> Step {
        Step::new(action, r"C:\x")
    }

    #[test]
    fn a_plan_leaves_out_what_it_says() {
        let plan = Plan { skips: vec![Group::Network, Group::Processes], reads: false, ..Plan::default() };
        assert!(plan.keeps(&step(Action::WroteFile)) && plan.keeps(&step(Action::StartedProcess)), "processes always stay");
        for action in [Action::Sent, Action::ReadFile, Action::OpenedKey] {
            assert!(!plan.keeps(&step(action)) && !plan.counts(&step(action)), "{action:?}");
        }
        let plan = Plan { skips: vec![Group::Files], compares: true, ..Plan::default() };
        assert!(!plan.keeps(&step(Action::CreatedFile)) && plan.counts(&step(Action::CreatedFile)), "a comparison has to know who made it");
        assert!(Group::ALL.iter().all(|group| !Plan::default().skips.contains(group)));
    }

    #[test]
    fn every_kind_of_script_has_its_program() {
        let (program, words) = opener(r"C:\a b\x.ps1", "-One 1").unwrap();
        assert!(program.ends_with("powershell.exe") && words.ends_with(r#"-File "C:\a b\x.ps1" -One 1"#) && !words.contains("Bypass"), "{words}");
        assert_eq!(opener(r"C:\a b\x.bat", "").unwrap().1, r#"/d /s /c ""C:\a b\x.bat" ""#);
        assert!(opener(r"C:\%PATH%\x.bat", "").is_err() && opener(r"C:\x.txt", "").is_err());
        assert!(opener(r"C:\x.vbs", "").unwrap().0.ends_with("wscript.exe"));
    }

    #[test]
    fn only_what_fits_is_started() {
        let folder = env::temp_dir().join(format!("RSTest_plan_{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let make = |name: &str| { let file = folder.join(name); std::fs::write(&file, "").unwrap(); file.to_string_lossy().into_owned() };
        let (script, other, program) = (make("RSTest_a.cmd"), make("a.cmd"), make("RSTest_a.exe"));
        let of = |sort| Plan { sort, ..Plan::default() };
        assert_eq!(of(Sort::Script).start_of(&script, true).unwrap().process, "cmd.exe");
        assert!(of(Sort::Script).start_of(&other, true).is_err() && of(Sort::Script).start_of(&program, true).is_err() && of(Sort::Game).start_of(&script, true).is_err());
        assert_eq!(of(Sort::Game).start_of(&program, true).unwrap().program, program);
        assert!(Plan { words: "a\nb".into(), ..of(Sort::App) }.start_of(&program, true).is_err());
        std::fs::write(format!("{script}:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        assert!(of(Sort::Script).start_of(&script, true).unwrap_err().to_string().contains("internet"));
        assert_eq!((guess(&script), guess(&program), guess(r"D:\x\RSTest_Setup.exe"), guess(r"D:\SteamLibrary\steamapps\common\Fern\Fern.exe")), (Sort::Script, Sort::App, Sort::Installer, Sort::Game));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
