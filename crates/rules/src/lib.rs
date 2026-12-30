//! Turns steps into findings. Residue's own rules and those of the person live side by side, and can be read again at any
//! time without starting anything new.

use std::{collections::HashSet, fs, path::{Path, PathBuf}};

use residue_core::steps::Action;
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

pub mod attack;
pub mod sigma;

pub use attack::Technique;
pub use sigma::{Level, Product, Ready, Rule, Seen};

const OWN: &str = include_str!("../rules/residue.yml");
/// Files of the person beyond this are not rules.
const LARGEST: u64 = 8 << 20;
const MOST_FILES: usize = 20_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    /// Comes with Residue.
    Residue,
    /// Made by the person, with the words of the timeline.
    #[serde(rename = "yours")]
    Own,
    Sigma,
    Yara,
}

/// A rule the way it is listed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export, rename = "Rule")]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub description: String,
    pub source: Source,
    /// Its file, if it is not one of ours.
    pub file: String,
    pub level: Level,
    pub techniques: Vec<Technique>,
    /// "ransomware", "stealer" and the like.
    pub labels: Vec<String>,
    pub is_on: bool,
    /// Why it cannot be used.
    pub problem: Option<String>,
    /// What it asks for and nobody here knows. It works without that.
    pub missing: Vec<String>,
}

/// All rules together.
#[derive(Default)]
pub struct Book {
    pub entries: Vec<Entry>,
    rules: Vec<(usize, Rule)>,
    by_action: Vec<Vec<u32>>,
    /// Files with YARA rules that are on.
    pub yara: Vec<PathBuf>,
}

fn files(folder: &Path, found: &mut Vec<PathBuf>, depth: usize) {
    let Ok(all) = fs::read_dir(folder) else { return };
    let mut all: Vec<PathBuf> = all.flatten().map(|entry| entry.path()).collect();
    all.sort();
    for path in all {
        if found.len() >= MOST_FILES {
            return;
        }
        if path.is_dir() && depth < 12 {
            files(&path, found, depth + 1);
        } else if fs::metadata(&path).is_ok_and(|about| about.is_file() && about.len() <= LARGEST) {
            found.push(path);
        }
    }
}

/// The documents of one file.
fn documents(text: &str) -> Result<Vec<Value>, String> {
    serde_saphyr::from_multiple::<Value>(text).map_err(|error| error.to_string().lines().next().unwrap_or_default().to_owned())
}

impl Book {
    /// Reads our rules and everything in the folder of the person. `off` has the ids that should not be used.
    pub fn load(folder: Option<&Path>, off: &HashSet<String>) -> Self {
        let mut book = Self { by_action: vec![Vec::new(); Action::ALL.len()], ..Self::default() };
        book.add(OWN, "", off);
        let mut found = Vec::new();
        if let Some(folder) = folder {
            files(folder, &mut found, 0);
            for path in &found {
                let name = path.strip_prefix(folder).unwrap_or(path).to_string_lossy().into_owned();
                match path.extension().and_then(|end| end.to_str()).map(str::to_lowercase).as_deref() {
                    Some("yml" | "yaml") => match fs::read_to_string(path) {
                        Ok(text) => book.add(&text, &name, off),
                        Err(error) => book.fail(&name, Source::Sigma, error.to_string()),
                    },
                    Some("yar" | "yara") => {
                        let is_on = !off.contains(&name);
                        if is_on {
                            book.yara.push(path.clone());
                        }
                        book.entries.push(Entry { id: name.clone(), title: name.clone(), description: String::new(), source: Source::Yara, file: name, level: Level::High, techniques: vec![], labels: vec![], is_on, problem: None, missing: vec![] });
                    }
                    _ => {}
                }
            }
        }
        book
    }

    fn fail(&mut self, file: &str, source: Source, problem: String) {
        self.entries.push(Entry { id: file.to_owned(), title: file.to_owned(), description: String::new(), source, file: file.to_owned(), level: Level::Info, techniques: vec![], labels: vec![], is_on: false, problem: Some(problem), missing: vec![] });
    }

    fn add(&mut self, text: &str, file: &str, off: &HashSet<String>) {
        let all = match documents(text) {
            Ok(all) => all,
            Err(problem) => return self.fail(file, Source::Sigma, problem),
        };
        for document in all.iter().filter(|document| !document.is_null()) {
            let text = |name: &str| document.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
            let is_own = document.pointer("/logsource/product").and_then(Value::as_str) == Some("residue");
            let source = if file.is_empty() { Source::Residue } else if is_own { Source::Own } else { Source::Sigma };
            match sigma::read(document) {
                Ok(mut rule) => {
                    // The same rule twice would be told twice.
                    if self.entries.iter().any(|known| known.id == rule.id) {
                        rule.id = format!("{} {file}", rule.id);
                    }
                    let is_on = !off.contains(&rule.id);
                    let place = self.entries.len();
                    self.entries.push(Entry { id: rule.id.clone(), title: rule.title.clone(), description: rule.description.clone(), source, file: file.to_owned(), level: rule.level, techniques: rule.techniques.iter().map(|id| Technique::new(id)).collect(), labels: rule.labels.clone(), is_on, problem: None, missing: rule.missing.clone() });
                    if is_on {
                        for action in &rule.actions {
                            self.by_action[*action as usize].push(self.rules.len() as u32);
                        }
                        self.rules.push((place, rule));
                    }
                }
                Err(problem) => {
                    let title = Some(text("title")).filter(|title| !title.is_empty()).unwrap_or_else(|| file.to_owned());
                    self.entries.push(Entry { id: Some(text("id")).filter(|id| !id.is_empty()).unwrap_or_else(|| title.clone()), title, description: text("description").trim().to_owned(), source, file: file.to_owned(), level: Level::from_name(&text("level")), techniques: vec![], labels: vec![], is_on: false, problem: Some(problem), missing: vec![] });
                }
            }
        }
    }

    pub fn len(&self) -> usize {
        self.rules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether any rule looks at this kind of step at all.
    pub fn is_wanted(&self, action: Action) -> bool {
        self.by_action.get(action as usize).is_some_and(|rules| !rules.is_empty())
    }

    pub fn uses_amount(&self, action: Action) -> bool {
        self.by_action.get(action as usize).is_some_and(|rules| rules.iter().any(|place| self.rules[*place as usize].1.uses_amount))
    }

    /// The rules that fit, by their place.
    pub fn fitting(&self, seen: Seen) -> Vec<u32> {
        let ready = Ready::from(seen);
        self.by_action.get(ready.action() as usize).into_iter().flatten().copied().filter(|place| self.rules[*place as usize].1.fits(&ready)).collect()
    }

    pub fn rule(&self, place: u32) -> (&Entry, &Rule) {
        let (entry, rule) = &self.rules[place as usize];
        (&self.entries[*entry], rule)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen<'a>(action: Action, target: &'a str, note: &'a str) -> Seen<'a> {
        Seen { action, target, note, amount: 0, is_ok: true, process: r"C:\a\setup.exe", line: "", parent: "", parent_line: "", other: "", data: "", is_made: false, product: &|_| Product::default() }
    }

    fn found(book: &Book, seen: Seen) -> Vec<String> {
        book.fitting(seen).into_iter().map(|place| book.rule(place).0.id.clone()).collect()
    }

    #[test]
    fn our_rules_are_all_right() {
        let book = Book::load(None, &HashSet::new());
        let broken: Vec<_> = book.entries.iter().filter(|entry| entry.problem.is_some() || !entry.missing.is_empty()).collect();
        assert!(broken.is_empty() && book.len() > 60, "{broken:#?}");
        assert!(book.entries.iter().flat_map(|entry| &entry.techniques).all(|technique| !technique.name.is_empty()), "every technique has a name");
        // Each of them can really happen.
        for place in 0..book.len() as u32 {
            assert!(!book.rule(place).1.actions.is_empty());
        }
    }

    #[test]
    fn says_what_happened() {
        use Action::*;
        let book = Book::load(None, &HashSet::new());
        for (action, target, note, id) in [
            (SetValue, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "Fern", "startup-run"),
            (CreatedFile, r"C:\Users\a\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Startup\x.lnk", "", "startup-folder"),
            (SetValue, r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon", "Shell", "startup-winlogon"),
            (CreatedTask, r"\Fern", "", "startup-task"), (StartedProcess, r"C:\Windows\System32\schtasks.exe", "schtasks /Create /tn x", "startup-task"),
            (CreatedService, "Fern", r"C:\a.exe", "startup-service"), (ControlledService, "Fern", "stop", "service-stopped"),
            (OpenedFile, r"C:\Users\a\AppData\Local\Google\Chrome\User Data\Default\Login Data", "", "read-browser"), (ReadFile, r"C:\Users\a\.ssh\id_rsa", "", "read-credentials"),
            (WroteMemory, "notepad.exe 7", "0x1", "injection-memory"), (StartedThreadThere, "notepad.exe 7", "0x1", "injection-thread"),
            (Connected, "93.184.216.34:443", "", "connected"), (Connected, "93.184.216.34:4444", "", "connected-port"), (LookedUp, "api.ipify.org", "", "public-address"),
            (StartedProcess, r"C:\Windows\System32\vssadmin.exe", "vssadmin delete shadows /all", "no-restore"), (StartedProcess, r"C:\Users\a\invoice.pdf.exe", "", "false-name"),
            (StartedProcess, r"C:\Users\a\svchost.exe", "", "false-windows"), (StartedProcess, r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe", "powershell -w hidden -enc AAAA", "hidden-script"),
            (WatchedInput, "keyboard", "everywhere", "watched-input"), (ReadScreen, "2560 × 1440", "", "screen"), (DeletedFile, r"C:\a.exe:Zone.Identifier", "", "mark-removed"), (CreatedFile, r"C:\a\b.txt:hidden", "", "hidden-stream"),
            (SetValue, r"HKCU\Control Panel\Desktop", "Wallpaper", "background"), (StartedProcess, r"C:\Windows\System32\curl.exe", "curl -o a.exe https://x.example/a", "tool-download"), (StartedProcess, r"C:\Windows\System32\net.exe", "net user bob x /add", "added-user"),
            (SetValue, r"HKLM\SYSTEM\CurrentControlSet\Control\Terminal Server", "fDenyTSConnections", "remote-control"), (SetValue, r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\System", "DisableTaskMgr", "tools-off"), (StartedProcess, r"C:\Windows\System32\attrib.exe", "attrib +h a.exe", "hid-files"),
            (StartedProcess, r"C:\a\x.exe", "x.exe -o stratum+tcp://pool.example:3333", "miner"), (StartedProcess, r"C:\Windows\System32\cmd.exe", "cmd /c ping 127.0.0.1 -n 3 & del a.exe", "deletes-itself"), (ReadValue, r"HKCU\Keyboard Layout\Preload", "1", "language-check"),
            (StartedProcess, r"C:\Windows\System32\shutdown.exe", "shutdown /r /t 0", "shutdown"), (Connected, "93.184.216.34:9001", "", "tor"), (OpenedFile, r"\\server\share\a.txt", "", "shares"), (RenamedFile, r"C:\Users\a\Documents\plan.docx.locked", "", "renamed-endings"), (CreatedFile, r"C:\Users\a\Documents\HOW_TO_DECRYPT.txt", "", "ransom-letter"),
            (AskedWmi, "SELECT * FROM AntiVirusProduct", "", "antivirus-discovery"), (SetValue, r"HKLM\SOFTWARE\Policies\Microsoft\Windows Defender", "DisableAntiSpyware", "defender"),
        ] {
            assert!(found(&book, seen(action, target, note)).contains(&id.to_owned()), "{id} for {target}: {:?}", found(&book, seen(action, target, note)));
        }
        assert!(found(&book, Seen { process: r"C:\Office\WINWORD.EXE", ..seen(StartedProcess, r"C:\Windows\System32\cmd.exe", "cmd /c a") }).contains(&"document-shell".to_owned()));
        assert!(!found(&book, seen(RenamedFile, r"C:\Users\a\Downloads\a.pdf.part", "")).contains(&"renamed-endings".to_owned()), "a download that is under way");
        assert_eq!(book.entries.iter().find(|entry| entry.id == "no-restore").unwrap().labels, ["ransomware"]);
        assert_eq!(found(&book, Seen { is_made: true, ..seen(StartedProcess, r"C:\a\b.exe", "") }), ["wrote-and-ran"]);
        for (action, target, note) in [(OpenedFile, r"C:\a\b.txt", ""), (SetValue, r"HKCU\Software\Fern", "Size"), (Connected, "127.0.0.1:5000", ""), (StartedProcess, r"C:\Windows\System32\svchost.exe", ""), (ReadScreen, "20 × 20", ""), (CreatedFile, r"C:\a\b.txt", ""), (CreatedFile, r"C:\Users\a\Documents\readme.txt", ""), (OpenedFile, r"C:\Users\a\AppData\Local\Fern\EBWebView\User Data\Local State", "")] {
            assert_eq!(found(&book, seen(action, target, note)), [""; 0], "{target}");
        }
    }

    #[test]
    fn reads_the_folder_again_and_again() {
        let folder = std::env::temp_dir().join(format!("RSTest_Rules_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("deep")).unwrap();
        fs::write(folder.join("deep/one.yml"), "title: Mine\nid: mine\nlevel: high\nlogsource: {product: residue}\ndetection:\n  a: {action: createdFile, target|endswith: .xyz}\n  condition: a\n---\ntitle: Theirs\nlogsource: {category: file_event, product: windows}\ndetection:\n  a: {TargetFilename|endswith: .xyz}\n  condition: a\n").unwrap();
        fs::write(folder.join("bad.yml"), "title: [").unwrap();
        fs::write(folder.join("linux.yml"), "title: Other\nlogsource: {product: linux}\ndetection: {a: {b: c}, condition: a}").unwrap();
        fs::write(folder.join("x.yar"), "rule x { condition: true }").unwrap();
        let book = Book::load(Some(&folder), &HashSet::new());
        assert_eq!(found(&book, seen(Action::CreatedFile, r"C:\a.xyz", "")), ["mine", "Theirs"]);
        let of = |name: &str| book.entries.iter().find(|entry| entry.title == name).unwrap();
        let expected = format!("deep{}one.yml", std::path::MAIN_SEPARATOR);
        assert_eq!((of("Mine").source, of("Theirs").source, of("Mine").file.as_str()), (Source::Own, Source::Sigma, expected.as_str()));
        assert!(of("bad.yml").problem.is_some() && of("Other").problem.as_ref().unwrap().contains("linux") && book.yara.len() == 1);
        fs::remove_file(folder.join("x.yar")).unwrap();
        let book = Book::load(Some(&folder), &HashSet::from(["mine".to_owned()]));
        assert_eq!(found(&book, seen(Action::CreatedFile, r"C:\a.xyz", "")), ["Theirs"]);
        assert!(book.yara.is_empty() && book.entries.iter().any(|entry| entry.id == "mine" && !entry.is_on));
        fs::remove_dir_all(&folder).unwrap();
    }
}
