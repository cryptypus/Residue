//! Asks the isolated reader. If a file ends it, that file says so and the others go on.

use std::{
    env,
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use residue_analyze::{Clue, Mentions, Report, memory::Inlay, code::{Alike, Code, Loose, Wanted}, texts::Text};
use residue_platform::cage::{self, Limits, Stopped};
pub use residue_worker::{Match, Wish, YaraRule};
use residue_worker::{Answer, Task};

#[derive(Debug, Default)]
pub struct Looked {
    pub report: Option<Box<Report>>,
    pub matches: Vec<Match>,
    /// Only for pieces of memory.
    pub mentions: Mentions,
    pub programs: Vec<Inlay>,
    /// For everything but a report, which has its own.
    pub clues: Vec<Clue>,
    /// What could not be done, and why.
    pub problems: Vec<String>,
}

/// Passwords of archives, only until the app is closed.
static PASSWORDS: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());

/// Opens what is locked in this file with a password from now on. An empty one is forgotten.
pub fn unlock(path: &Path, password: &str) {
    if let Ok(mut all) = PASSWORDS.lock() {
        all.retain(|(other, _)| other != path);
        if !password.is_empty() {
            all.push((path.to_owned(), password.chars().take(500).collect()));
        }
    }
}

fn password_of(path: &Path) -> Option<String> {
    PASSWORDS.lock().ok()?.iter().find(|(other, _)| other == path).map(|(_, password)| password.clone())
}

#[derive(Debug, Default)]
pub struct Rules {
    pub found: Vec<YaraRule>,
    pub problems: Vec<(String, String)>,
}

pub struct Reader {
    program: PathBuf,
    pub limits: Limits,
}

const AT_ONCE: usize = 64;
/// Unpacking everything in a large installer takes a while.
const LONGEST: Duration = Duration::from_secs(300);

impl Reader {
    /// It lies next to the app, and in tests some folders above them.
    pub fn new() -> io::Result<Self> {
        let own = env::current_exe()?;
        let name = if cfg!(windows) { "residue-worker.exe" } else { "residue-worker" };
        let program = own.ancestors().skip(1).take(if cfg!(debug_assertions) { 7 } else { 1 }).map(|folder| folder.join(name)).find(|file| file.is_file()).ok_or_else(|| io::Error::other(format!("{name} is missing")))?;
        Ok(Self { program, limits: Limits { memory: 2 << 30, time: Duration::from_secs(120), output: 256 << 20 } })
    }

    /// Whether these rules are right, and what is in them.
    pub fn check(&self, rules: &[(String, String)]) -> Result<Rules, Stopped> {
        let mut answer = Rules::default();
        self.ask(&[], Task { names: vec![], rules: rules.to_vec(), wish: Wish::Nothing, inside: vec![], password: None }, |said| if let Answer::Rules { found, problems } = said { answer = Rules { found, problems } })?;
        Ok(answer)
    }

    /// Everything about one file, or about a file inside it.
    pub fn report(&self, path: &Path, inside: &[u32], rules: &[(String, String)]) -> io::Result<Looked> {
        let mut looked = Looked::default();
        let result = self.about(&[path], inside, rules, Wish::Report, |said| match said {
            Answer::Report(_, report) => looked.report = Some(report),
            Answer::Matches(_, matches) => looked.matches = matches,
            Answer::Failed(_, why) => looked.problems.push(why),
            _ => {}
        });
        match result {
            Err(why) if looked.report.is_none() => return Err(why),
            Err(why) => looked.problems.push(why.to_string()),
            Ok(()) if looked.report.is_none() => return Err(io::Error::other(looked.problems.pop().unwrap_or_else(|| "It could not be read".to_owned()))),
            Ok(()) => {}
        }
        Ok(looked)
    }

    pub fn texts(&self, path: &Path, inside: &[u32]) -> io::Result<(Vec<Text>, bool)> {
        self.one(&[path], inside, Wish::Texts, |said| if let Answer::Texts(all, is_whole) = said { Some((all, is_whole)) } else { None })
    }

    pub fn functions(&self, path: &Path, inside: &[u32]) -> io::Result<Code> {
        self.one(&[path], inside, Wish::Functions, |said| if let Answer::Functions(code) = said { Some(code) } else { None })
    }

    /// Some of its instructions, by what is known from its functions.
    pub fn part(&self, path: &Path, inside: &[u32], wanted: Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>> {
        self.one(&[path], inside, Wish::Part(wanted), |said| if let Answer::Part(part) = said { Some(part) } else { None })
    }

    pub fn lines(&self, path: &Path, inside: &[u32]) -> io::Result<(Vec<String>, bool)> {
        self.one(&[path], inside, Wish::Lines, |said| if let Answer::Lines(all, is_whole) = said { Some((all, is_whole)) } else { None })
    }

    /// Up to a megabyte from here on, in base64, and the size of the whole.
    pub fn bytes(&self, path: &Path, inside: &[u32], from: u64) -> io::Result<(String, u64)> {
        self.one(&[path], inside, Wish::Bytes(from), |said| if let Answer::Bytes(part, all) = said { Some((part, all)) } else { None })
    }

    /// Writes the file, or the one inside of it, to another place. It is only copied, never opened.
    pub fn copy(&self, path: &Path, inside: &[u32], to: &mut impl io::Write) -> io::Result<()> {
        let (mut left, mut problem) = (None, None);
        let patient = Self { program: self.program.clone(), limits: Limits { output: 3 << 30, ..self.limits } };
        patient.about(&[path], inside, &[], Wish::Whole, |said| match said {
            Answer::Bytes(part, all) => {
                let written = STANDARD.decode(part).map_err(io::Error::other).and_then(|part| to.write_all(&part).map(|()| part.len() as u64));
                match written {
                    Ok(count) => left = left.unwrap_or(all).checked_sub(count),
                    Err(error) => problem = Some(error),
                }
            }
            Answer::Failed(_, why) => problem = Some(io::Error::other(why)),
            _ => {}
        })?;
        match (problem, left) {
            (Some(problem), _) => Err(problem),
            (None, Some(0)) => Ok(()),
            _ => Err(io::Error::other("It could not be read")),
        }
    }

    /// Where a text comes next, in one or two bytes for a letter. "4d 5a" means bytes.
    pub fn find(&self, path: &Path, inside: &[u32], from: u64, text: &str) -> io::Result<Option<u64>> {
        let pairs: Vec<&str> = text.split_whitespace().collect();
        let bytes = pairs.iter().map(|pair| if pair.len() == 2 { u8::from_str_radix(pair, 16).ok() } else { None }).collect::<Option<Vec<u8>>>();
        let words = match bytes {
            Some(bytes) if !bytes.is_empty() => vec![bytes],
            _ => vec![text.as_bytes().to_vec(), text.encode_utf16().flat_map(u16::to_le_bytes).collect()],
        };
        self.one(&[path], inside, Wish::Find(from, words), |said| if let Answer::Place(place) = said { Some(place) } else { None })
    }

    /// What the code of both has in common.
    pub fn alike(&self, path: &Path, inside: &[u32], other: &Path) -> io::Result<Alike> {
        self.one(&[path, other], inside, Wish::Alike, |said| if let Answer::Alike(alike) = said { Some(alike) } else { None })
    }

    fn one<T>(&self, paths: &[&Path], inside: &[u32], wish: Wish, pick: impl Fn(Answer) -> Option<T>) -> io::Result<T> {
        let (mut found, mut problem) = (None, None);
        self.about(paths, inside, &[], wish, |said| match said {
            Answer::Failed(_, why) => problem = Some(why),
            said => if let Some(own) = pick(said) { found = Some(own) },
        })?;
        found.ok_or_else(|| io::Error::other(problem.unwrap_or_else(|| "It could not be read".to_owned())))
    }

    fn about(&self, paths: &[&Path], inside: &[u32], rules: &[(String, String)], wish: Wish, heard: impl FnMut(Answer)) -> io::Result<()> {
        let files = paths.iter().map(File::open).collect::<io::Result<Vec<_>>>()?;
        let names = paths.iter().map(|path| name(path)).collect();
        let slow = Self { program: self.program.clone(), limits: Limits { time: self.limits.time.max(LONGEST), ..self.limits } };
        slow.ask(&files, Task { names, rules: rules.to_vec(), wish, inside: inside.to_vec(), password: paths.first().and_then(|path| password_of(path)) }, heard).map_err(|why| io::Error::other(why.to_string()))
    }

    /// What the rules say about many files.
    pub fn look(&self, files: &[&Path], rules: &[(String, String)]) -> Vec<Looked> {
        self.look_for(files, rules, &Wish::Nothing)
    }

    /// The same for pieces of memory, and what is written in them.
    pub fn memory(&self, files: &[&Path], rules: &[(String, String)]) -> Vec<Looked> {
        self.look_for(files, rules, &Wish::Memory)
    }

    fn look_for(&self, files: &[&Path], rules: &[(String, String)], wish: &Wish) -> Vec<Looked> {
        let mut all: Vec<Looked> = files.iter().map(|_| Looked::default()).collect();
        let mut open = Vec::new();
        for (place, path) in files.iter().enumerate() {
            match File::open(path) {
                Ok(file) => open.push((place, file, name(path))),
                Err(error) => all[place].problems.push(error.to_string()),
            }
        }
        let mut next = 0;
        while next < open.len() {
            let part = &open[next..(next + AT_ONCE).min(open.len())];
            let part_files = part.iter().map(|(_, file, _)| file.try_clone()).collect::<io::Result<Vec<_>>>();
            let mut begun = 0;
            let task = Task { names: part.iter().map(|(.., name)| name.clone()).collect(), rules: rules.to_vec(), wish: wish.clone(), inside: vec![], password: None };
            let result = match part_files {
                Ok(files) => self.ask(&files, task, |said| match said {
                    Answer::Begin(place) => begun = place,
                    Answer::Matches(place, matches) => if let Some((place, ..)) = part.get(place) { all[*place].matches = matches },
                    Answer::Memory(place, mentions, programs) => if let Some((place, ..)) = part.get(place) { (all[*place].mentions, all[*place].programs) = (mentions, programs) },
                    Answer::Clues(place, clues) => if let Some((place, ..)) = part.get(place) { all[*place].clues = clues },
                    Answer::Failed(place, why) => if let Some((place, ..)) = part.get(place) { all[*place].problems.push(why) },
                    _ => {}
                }),
                Err(error) => Err(error.into()),
            };
            match result {
                Ok(()) => next += part.len(),
                // Nothing can be read this way.
                Err(Stopped::Failed(why)) => {
                    part.iter().for_each(|(place, ..)| all[*place].problems.push(Stopped::Failed(why.clone()).to_string()));
                    next += part.len();
                }
                Err(why) => {
                    if let Some((place, ..)) = part.get(begun) {
                        all[*place].problems.push(why.to_string());
                    }
                    next += begun + 1;
                }
            }
        }
        all
    }

    fn ask(&self, files: &[File], task: Task, mut heard: impl FnMut(Answer)) -> Result<(), Stopped> {
        let task = serde_json::to_vec(&task).map_err(|error| Stopped::Failed(error.to_string()))?;
        cage::run(&self.program, files, &task, self.limits, |line| {
            if let Ok(answer) = serde_json::from_str(line) {
                heard(answer);
            }
        })
    }
}

fn name(path: &Path) -> String {
    path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}
