//! What the steps mean. Every finding keeps the exact steps it comes from. Like the graph it is made from the timeline
//! alone, grows with it, and starts anew when the rules change.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock, Mutex},
};

use residue_core::steps::Action;
use residue_platform::about;
use residue_rules::{Book, Level, Product, Seen, Technique};
use serde::Serialize;
use ts_rs::TS;

use crate::{graph::Digest, timeline::{Names, SIZE, Slot, Timeline}};

pub use residue_rules::Source;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub title: String,
    pub description: String,
    pub source: Source,
    pub level: Level,
    pub techniques: Vec<Technique>,
    /// "ransomware", "stealer" and the like.
    pub labels: Vec<String>,
    /// The malware that a rule knows by name, or nothing.
    pub family: String,
    /// How many steps it comes from, and the first of them.
    pub count: usize,
    pub step: usize,
    /// Microseconds since the start.
    #[ts(type = "number")]
    pub first: u64,
    /// Who did it, such as "app.exe 77", and to what. Only some of them.
    pub processes: Vec<String>,
    pub targets: Vec<String>,
    /// Finds its steps in the timeline.
    pub search: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Findings {
    /// 0 to 10.
    pub score: u8,
    /// The worst first.
    pub findings: Vec<Finding>,
    /// Files that could not be compared with the rules, and why.
    pub gaps: Vec<String>,
}

/// The worst finding decides. Several of the same kind weigh a little more.
pub fn score(levels: impl Iterator<Item = Level>) -> u8 {
    let mut counts = [0usize; 5];
    levels.for_each(|level| counts[level as usize] += 1);
    let base = [1, 2, 4, 7, 9];
    counts.iter().zip(base).rev().find(|(count, _)| **count > 0).map_or(0, |(count, base)| base + u8::from(*count >= 3))
}

/// Everything that one rule has found.
#[derive(Default)]
struct Hits {
    steps: Vec<u32>,
    first: u64,
    processes: Vec<u16>,
    targets: Vec<u32>,
    /// For rules that need many different ones.
    different: HashSet<u32>,
}

#[derive(PartialEq, Eq, Hash)]
struct Same {
    process: u16,
    action: u8,
    is_ok: bool,
    is_made: bool,
    target: u32,
    note: u32,
    amount: u64,
}

pub(crate) struct Marks {
    book: Arc<Book>,
    seen: usize,
    told: usize,
    hits: HashMap<u32, Hits>,
    /// The same thing happens again and again, and the answer stays the same.
    known: HashMap<Same, Arc<[u32]>>,
    /// Files the app has written, in lower case, and the names that were compared with them.
    made: HashSet<String>,
    /// Names of addresses.
    hosts: HashMap<String, u32>,
}

/// Remembering more would need too much memory. Then it is simply asked again.
const MOST_KNOWN: usize = 2_000_000;
const MOST_STEPS: usize = 5_000_000;
const MOST_EXAMPLES: usize = 8;

/// Programs say it themselves, or it was written down when they ran. Those of another PC are never looked for on this one.
fn product_of(path: &str, names: &Names, is_foreign: bool) -> Product {
    match names.about.products.get(&path.to_lowercase()) {
        Some([original, description, product, company]) => Product { original: original.clone(), description: description.clone(), product: product.clone(), company: company.clone() },
        None if is_foreign => Product::default(),
        None => product(path),
    }
}

pub(crate) fn product(path: &str) -> Product {
    static KNOWN: LazyLock<Mutex<HashMap<String, Product>>> = LazyLock::new(Mutex::default);
    let Ok(mut known) = KNOWN.lock() else { return Product::default() };
    known.entry(path.to_lowercase()).or_insert_with(|| {
        let mut texts = about::texts(path, &["OriginalFilename", "FileDescription", "ProductName", "CompanyName"]).into_iter();
        let mut next = || texts.next().flatten().unwrap_or_default();
        Product { original: next(), description: next(), product: next(), company: next() }
    }).clone()
}

impl Marks {
    fn new(book: &Arc<Book>) -> Self {
        Self { book: Arc::clone(book), seen: 0, told: 0, hits: HashMap::new(), known: HashMap::new(), made: HashSet::new(), hosts: HashMap::new() }
    }

    fn update(&mut self, timeline: &Timeline, names: &Names, digest: &Digest) {
        const AT_ONCE: usize = 1 << 16;
        let count = digest.seen();
        let parents: Vec<Option<usize>> = names.about.processes.iter().enumerate().map(|(place, process)| names.about.processes.iter().take(place).rposition(|other| other.id == process.parent && process.parent != 0)).collect();
        // What a value holds is told a moment after it was set.
        if self.told != names.about.data.len() {
            self.told = names.about.data.len();
            self.known.retain(|same, _| same.action != Action::SetValue as u8);
        }
        while self.seen < count {
            let bytes = timeline.read_rows(self.seen, (self.seen + AT_ONCE).min(count));
            if bytes.is_empty() {
                return;
            }
            for bytes in bytes.chunks_exact(SIZE) {
                self.look(names, digest, &parents, &Slot::read(bytes), timeline.is_foreign);
                self.seen += 1;
            }
        }
    }

    fn look(&mut self, names: &Names, digest: &Digest, parents: &[Option<usize>], slot: &Slot, is_foreign: bool) {
        use Action::*;
        let text = |place: u32| names.texts.get(place as usize).map_or("", |text| &**text);
        let (action, target) = (slot.action(), text(slot.target));
        let is_wanted = self.book.is_wanted(action);
        let is_made = is_wanted && matches!(action, StartedProcess | Loaded | DeletedFile | OpenedFile | SetValue) && !self.made.is_empty() && {
            let data = if action == SetValue { names.about.data.get(&(slot.target, slot.note)).map_or("", String::as_str) } else { target };
            self.made.contains(&data.trim_matches('"').to_lowercase())
        };
        if slot.is_ok() {
            match action {
                CreatedFile | WroteFile | RenamedFile if !self.made.contains(target) => drop(self.made.insert(target.to_lowercase())),
                LookedUp => text(slot.note).split(", ").filter(|address| !address.is_empty()).for_each(|address| {
                    self.hosts.insert(address.to_owned(), slot.target);
                }),
                _ => {}
            }
        }
        if !is_wanted {
            return;
        }
        let same = Same { process: slot.process, action: action as u8, is_ok: slot.is_ok(), is_made, target: slot.target, note: slot.note, amount: if self.book.uses_amount(action) { slot.amount } else { 0 } };
        let fitting = match self.known.get(&same) {
            Some(known) => Arc::clone(known),
            None => {
                let about = |place: Option<usize>| place.and_then(|place| names.about.processes.get(place)).map_or("", |process| process.path.as_str());
                let own = usize::from(slot.process);
                let parent = parents.get(own).copied().flatten();
                let other = if matches!(action.group(), residue_core::steps::Group::Injection) || action == OpenedProcess {
                    let id = target.rsplit([' ', '#']).next().and_then(|id| id.parse::<u32>().ok());
                    names.about.processes.iter().rev().find(|process| Some(process.id) == id).map_or(target, |process| process.path.as_str())
                } else {
                    ""
                };
                let data = match action {
                    SetValue => names.about.data.get(&(slot.target, slot.note)).map_or("", String::as_str),
                    Connected | Accepted => target.rsplit_once(':').and_then(|(address, _)| self.hosts.get(address.trim_matches(['[', ']']))).map_or("", |host| text(*host)),
                    _ => "",
                };
                let fitting: Arc<[u32]> = self.book.fitting(Seen {
                    action, target, note: text(slot.note), amount: slot.amount, is_ok: slot.is_ok(), process: about(Some(own)), line: text(digest.line(own)), parent: about(parent), parent_line: parent.map_or("", |parent| text(digest.line(parent))),
                    other, data, is_made, product: &|path| product_of(path, names, is_foreign),
                }).into();
                // The same value can be set to something else the next time.
                if self.known.len() < MOST_KNOWN && (action != SetValue || data.is_empty()) {
                    self.known.insert(same, Arc::clone(&fitting));
                }
                fitting
            }
        };
        for rule in &*fitting {
            let least = self.book.rule(*rule).1.least;
            let hits = self.hits.entry(*rule).or_insert_with(|| Hits { first: slot.time, ..Hits::default() });
            if hits.steps.len() < MOST_STEPS {
                hits.steps.push(self.seen as u32);
            }
            if hits.processes.len() < MOST_EXAMPLES && !hits.processes.contains(&slot.process) {
                hits.processes.push(slot.process);
            }
            if hits.targets.len() < MOST_EXAMPLES && slot.target != 0 && !hits.targets.contains(&slot.target) {
                hits.targets.push(slot.target);
            }
            if hits.different.len() < least {
                hits.different.insert(slot.target);
            }
        }
    }

    fn is_told(&self, rule: u32) -> bool {
        self.hits.get(&rule).is_some_and(|hits| hits.different.len() >= self.book.rule(rule).1.least)
    }

    fn findings(&self, names: &Names) -> Findings {
        let text = |place: &u32| names.texts.get(*place as usize).map_or_else(String::new, |text| text.to_string());
        let mut findings: Vec<Finding> = self.hits.iter().filter(|(rule, _)| self.is_told(**rule)).map(|(rule, hits)| {
            let (entry, _) = self.book.rule(*rule);
            Finding {
                id: entry.id.clone(), title: entry.title.clone(), description: entry.description.clone(), source: entry.source, level: entry.level, techniques: entry.techniques.clone(), labels: entry.labels.clone(), family: String::new(),
                count: hits.steps.len(), step: hits.steps.first().map_or(0, |step| *step as usize), first: hits.first / 10,
                processes: hits.processes.iter().filter_map(|place| names.about.processes.get(usize::from(*place))).map(|process| process.label()).collect(),
                targets: hits.targets.iter().map(text).collect(), search: format!("finding:\"{}\"", entry.id),
            }
        }).collect();
        let in_files = names.about.matches.iter().map(|(path, matches)| (path.clone(), format!("target:\"{path}\""), matches));
        let in_memory = names.about.memory.matches.iter().map(|(process, matches)| (format!("Memory of {process}"), format!("process:\"{process}\""), matches));
        for (path, search, matches) in in_files.chain(in_memory) {
            for found in matches {
                let id = format!("yara:{}", found.rule.name);
                match findings.iter_mut().find(|finding| finding.id == id) {
                    Some(finding) => {
                        finding.count += 1;
                        if !finding.search.contains(&search) {
                            finding.search.push_str(&format!(" {search}"));
                        }
                        if finding.targets.len() < MOST_EXAMPLES && !finding.targets.contains(&path) {
                            finding.targets.push(path.clone());
                        }
                    }
                    None => findings.push(Finding {
                        id, title: found.rule.name.clone(), description: found.rule.description.clone(), source: Source::Yara, level: Level::from_name(&found.rule.level), techniques: found.rule.techniques.iter().map(|id| Technique::new(id)).collect(), labels: found.rule.labels.clone(), family: found.rule.family.clone(),
                        count: 1, step: 0, first: 0, processes: vec![], targets: vec![path.clone()], search: search.clone(),
                    }),
                }
            }
        }
        let sent = &names.about.sent;
        if !sent.is_empty() {
            findings.push(Finding {
                id: "planted-sent".into(), title: "Sent planted secrets to somebody".into(), description: "Something that is only in the planted files left the machine.".into(), source: Source::Residue, level: Level::Critical, techniques: vec![Technique::new("T1041")], labels: vec!["stealer".into()], family: String::new(),
                count: sent.len(), step: 0, first: 0, processes: vec![], targets: sent.iter().take(MOST_EXAMPLES).cloned().collect(), search: sent.iter().take(MOST_EXAMPLES).map(|path| format!("target:\"{path}\"")).collect::<Vec<_>>().join(" "),
            });
        }
        findings.sort_by(|a, b| b.level.cmp(&a.level).then(a.first.cmp(&b.first)).then_with(|| a.title.cmp(&b.title)));
        // One with a name is known, and not only suspicious.
        let score = if findings.iter().any(|finding| !finding.family.is_empty()) { 10 } else { score(findings.iter().map(|finding| finding.level)) };
        Findings { score, findings, gaps: names.about.unread.iter().chain(&names.about.memory.gaps).cloned().collect() }
    }

    /// The steps of a finding, in order.
    pub(crate) fn steps(&self, id: &str) -> Vec<u32> {
        let mut steps: Vec<u32> = self.hits.iter().filter(|(rule, _)| self.book.rule(**rule).0.id.eq_ignore_ascii_case(id)).flat_map(|(_, hits)| hits.steps.iter().copied()).collect();
        steps.sort_unstable();
        steps
    }
}

impl Timeline {
    /// Looks at everything new with these rules, or at everything if they are others than the last time.
    pub fn findings(&self, book: &Arc<Book>) -> Option<Findings> {
        let mut digest = self.digest.lock().ok()?;
        let mut marks = self.marks.lock().ok()?;
        let names = self.names.read().ok()?;
        digest.update(self, &names);
        if marks.as_ref().is_none_or(|marks| !Arc::ptr_eq(&marks.book, book)) {
            *marks = Some(Marks::new(book));
            if let Ok(mut scans) = self.scans.lock() {
                scans.clear();
            }
        }
        let marks = marks.as_mut()?;
        marks.update(self, &names, &digest);
        Some(marks.findings(&names))
    }
}
