//! The rules in use: ours and those in the folder of the person. They can be read again, switched off and tried on old
//! recordings at any time.

use std::{
    collections::HashSet,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Path, PathBuf},
    sync::{Arc, RwLock},
};

use residue_rules::{Book, Entry, Level, Source, Technique};
use serde::Serialize;
use ts_rs::TS;

use crate::{Setup, findings::Finding, reader::Reader, recording::Recordings, store, timeline::Timeline};

/// Files that are compared after a watch. An installer can write many more, but they rarely matter.
const MOST_FILES: usize = 3000;
const LARGEST: u64 = 128 << 20;

pub struct Rulebook {
    pub folder: PathBuf,
    off: PathBuf,
    now: RwLock<Option<Arc<Rules>>>,
}

/// All that is on at one moment.
pub struct Rules {
    pub book: Arc<Book>,
    /// The files with YARA rules, and their text.
    pub yara: Vec<(String, String)>,
    /// Another one after any change.
    pub stamp: String,
}

/// One thing the rules find in an old recording.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Tried {
    pub recording: String,
    pub name: String,
    /// Of the whole recording, 0 to 10.
    pub score: u8,
    pub finding: Finding,
}

fn failed<T>(_: T) -> io::Error {
    io::Error::other("The rules cannot be read right now")
}

impl Rulebook {
    pub fn new(setup: &Setup) -> Self {
        Self { folder: setup.data.join("rules"), off: setup.data.join("rules-off.json"), now: RwLock::new(None) }
    }

    pub fn now(&self) -> io::Result<Arc<Rules>> {
        if let Some(rules) = &*self.now.read().map_err(failed)? {
            return Ok(Arc::clone(rules));
        }
        self.reload()
    }

    /// Reads all of them again. Findings are made anew the next time somebody asks.
    pub fn reload(&self) -> io::Result<Arc<Rules>> {
        let mut now = self.now.write().map_err(failed)?;
        let off: HashSet<String> = store::read_json(&self.off).unwrap_or_default();
        let mut book = Book::load(Some(&self.folder), &off);
        let mut yara: Vec<(String, String)> = Vec::new();
        for path in &book.yara {
            let name = path.strip_prefix(&self.folder).unwrap_or(path).to_string_lossy().into_owned();
            // Old collections are not always UTF-8.
            if let Ok(bytes) = fs::read(path) {
                yara.push((name, String::from_utf8_lossy(&bytes).into_owned()));
            }
        }
        if !yara.is_empty() {
            let checked = Reader::new().and_then(|reader| reader.check(&yara).map_err(|why| io::Error::other(why.to_string())));
            for entry in book.entries.iter_mut().filter(|entry| entry.source == Source::Yara && entry.is_on) {
                match &checked {
                    Err(problem) => entry.problem = Some(problem.to_string()),
                    Ok(checked) => {
                        entry.problem = checked.problems.iter().find(|(name, _)| *name == entry.file).map(|(_, why)| why.clone());
                        let own: Vec<_> = checked.found.iter().filter(|rule| rule.file == entry.file).collect();
                        entry.level = own.iter().map(|rule| Level::from_name(&rule.level)).max().unwrap_or(Level::Info);
                        entry.description = own.iter().map(|rule| rule.name.as_str()).take(200).collect::<Vec<_>>().join(", ");
                        let mut techniques: Vec<&String> = own.iter().flat_map(|rule| &rule.techniques).collect();
                        techniques.sort();
                        techniques.dedup();
                        entry.techniques = techniques.into_iter().map(|id| Technique::new(id)).collect();
                    }
                }
            }
            yara.retain(|(name, _)| book.entries.iter().any(|entry| entry.file == *name && entry.problem.is_none()));
        }
        let mut stamp = DefaultHasher::new();
        (env!("CARGO_PKG_VERSION"), format!("{:?}", book.entries), &yara).hash(&mut stamp);
        for entry in book.entries.iter().filter(|entry| !entry.file.is_empty()) {
            fs::metadata(self.folder.join(&entry.file)).ok().map(|about| (about.len(), about.modified().ok())).hash(&mut stamp);
        }
        let rules = Arc::new(Rules { book: Arc::new(book), yara, stamp: format!("{:016x}", stamp.finish()) });
        *now = Some(Arc::clone(&rules));
        Ok(rules)
    }

    pub fn list(&self) -> io::Result<Vec<Entry>> {
        Ok(self.now()?.book.entries.clone())
    }

    /// Switches some on or off and remembers it.
    pub fn set(&self, ids: &[String], is_on: bool) -> io::Result<()> {
        let mut off: HashSet<String> = store::read_json(&self.off).unwrap_or_default();
        for id in ids {
            if is_on { off.remove(id) } else { off.insert(id.clone()) };
        }
        fs::create_dir_all(self.off.parent().unwrap_or(Path::new(".")))?;
        store::write_json(&self.off, &off)?;
        self.reload().map(drop)
    }

    /// Compares the files that were written with the rules about files. Quick if there are none.
    pub fn look_at_files(&self, timeline: &Timeline) {
        let Ok(rules) = self.now() else { return };
        if rules.yara.is_empty() {
            return;
        }
        let mut gaps = Vec::new();
        let mut files = timeline.written();
        let count = files.len();
        files.retain(|file| fs::metadata(file).is_ok_and(|about| (1..=LARGEST).contains(&about.len())));
        files.truncate(MOST_FILES);
        if files.len() < count {
            gaps.push(format!("{} files were empty, too large or too many", count - files.len()));
        }
        match Reader::new() {
            Err(error) => gaps.push(error.to_string()),
            Ok(reader) => {
                let looked = reader.look(&files.iter().map(PathBuf::as_path).collect::<Vec<_>>(), &rules.yara);
                let mut matches = Vec::new();
                for (file, looked) in files.iter().zip(looked) {
                    let path = file.to_string_lossy().into_owned();
                    gaps.extend(looked.problems.iter().map(|why| format!("{path}: {why}")));
                    if !looked.matches.is_empty() {
                        matches.push((path, looked.matches));
                    }
                }
                timeline.mark(matches, gaps);
                return;
            }
        }
        timeline.mark(vec![], gaps);
    }

    /// Searches the memory that was taken so far, also with the rules about files.
    pub fn look_at_memory(&self, timeline: &Timeline) {
        timeline.read_memory(self.now().map(|rules| rules.yara.clone()).as_deref().unwrap_or_default());
    }

    /// Asks all recordings with a timeline what the rules find now.
    pub fn try_on_recordings(&self, setup: &Setup) -> io::Result<Vec<Tried>> {
        let (rules, recordings) = (self.now()?, Recordings::new(setup));
        Ok(recordings.list()?.into_iter().filter_map(|recording| {
            let timeline = recordings.timeline(&recording.id).ok()?;
            let found = timeline.findings(&rules.book)?;
            Some(found.findings.into_iter().map(move |finding| Tried { finding, score: found.score, recording: recording.id.clone(), name: recording.name.clone() }).collect::<Vec<_>>())
        }).flatten().collect())
    }
}
