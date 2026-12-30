//! One question for all recordings: `process:setup.exe action:write path:*.dll | group by folder`.

use std::{cell::OnceCell, collections::{HashMap, HashSet}, io, sync::Arc};

use residue_analyze::ClueKind;
use residue_core::steps::{Action, Group};
use residue_rules::Book;
use serde::Serialize;
use ts_rs::TS;

use crate::{
    Setup,
    lists::{Query, amount, name_of},
    findings::Findings,
    recording::{Recording, Recordings, Stage},
    sandboxed::Run,
    store,
    search::{Pattern, Piece, pieces, typed},
    timeline::{Names, PER_SECOND, Participant, Slot},
};

/// Steps that are kept to be shown. All of them are counted.
const MOST_HITS: usize = 100_000;
const MOST_GROUPS: usize = 200_000;

/// One step that fits.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub recording: String,
    pub name: String,
    /// Its place in that recording.
    pub step: usize,
    /// Microseconds since its start.
    #[ts(type = "number")]
    pub time: u64,
    pub process: String,
    pub action: Action,
    pub target: String,
    pub note: String,
    #[ts(type = "number")]
    pub size: u64,
}

/// Steps that have something in common.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Bundle {
    pub name: String,
    pub steps: usize,
    /// How many different files, keys or hosts.
    pub targets: usize,
    #[ts(type = "number")]
    pub size: u64,
    /// The recordings it is in, by name.
    pub recordings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum By {
    Folder,
    Path,
    Name,
    Type,
    Process,
    Action,
    Kind,
    Host,
    Recording,
}

/// What came out of it, without the rows.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub steps: usize,
    /// Recordings that were looked at, and those with something in them.
    pub searched: usize,
    pub fitting: usize,
    /// Recordings that have no timeline, or one that cannot be read.
    pub skipped: usize,
    pub by: Option<By>,
    /// True if not everything is shown.
    pub is_cut: bool,
}

pub enum Answer {
    Hits(Vec<Hit>),
    Bundles(Vec<Bundle>),
}

/// What is asked about the whole recording and not about the steps in it.
const ABOUT: [&str; 13] = ["recording", "tag", "score", "in", "sha256", "family", "url", "domain", "ip", "wallet", "from", "to", "technique"];

/// Everything between two ORs.
#[derive(Debug, Default, PartialEq)]
struct Case {
    search: String,
    /// The same field twice means one or the other.
    about: Vec<(String, Piece)>,
}

/// The parts between the bars.
#[derive(Debug, PartialEq)]
struct Question {
    cases: Vec<Case>,
    by: Option<By>,
    top: Option<usize>,
}

fn wrong(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, what.into())
}

/// The parts of a text at every bar that is not in quotes.
fn parts(text: &str) -> Vec<&str> {
    let (mut found, mut from, mut is_quoted) = (Vec::new(), 0, false);
    for (at, letter) in text.char_indices() {
        match letter {
            '"' => is_quoted = !is_quoted,
            '|' if !is_quoted => {
                found.push(&text[from..at]);
                from = at + 1;
            }
            _ => {}
        }
    }
    found.push(&text[from..]);
    found
}

impl Question {
    fn read(text: &str) -> io::Result<Self> {
        let all = parts(text);
        let mut question = Self { cases: vec![], by: None, top: None };
        let (mut case, mut own, mut is_not) = (Case::default(), Vec::new(), false);
        for piece in pieces(all[0]) {
            match piece.text.as_str() {
                "AND" => continue,
                "NOT" => { is_not = true; continue; }
                "OR" => {
                    case.search = std::mem::take(&mut own).join(" ");
                    question.cases.push(std::mem::take(&mut case));
                    continue;
                }
                _ => {}
            }
            let piece = Piece { is_not: piece.is_not != std::mem::take(&mut is_not), text: piece.text };
            match piece.text.split_once(':') {
                Some((field, value)) if !value.is_empty() && ABOUT.iter().any(|known| known.eq_ignore_ascii_case(field)) => {
                    let field = field.to_lowercase();
                    if matches!(field.as_str(), "from" | "to") && day(value).is_none() {
                        return Err(wrong("A day is written as 2026-12-30"));
                    }
                    case.about.push((field, Piece { text: value.to_owned(), is_not: piece.is_not }));
                }
                _ => own.push(typed(&piece)),
            }
        }
        case.search = own.join(" ");
        question.cases.push(case);
        for command in &all[1..] {
            let words: Vec<String> = command.split_whitespace().map(str::to_lowercase).collect();
            match words.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
                ["group", "by", what] => {
                    question.by = Some(match *what {
                        "folder" => By::Folder,
                        "path" | "target" | "file" => By::Path,
                        "name" => By::Name,
                        "type" => By::Type,
                        "process" => By::Process,
                        "action" => By::Action,
                        "kind" => By::Kind,
                        "host" => By::Host,
                        "recording" => By::Recording,
                        other => return Err(wrong(format!("Steps cannot be grouped by {other}. Known are folder, path, name, type, process, action, kind, host and recording"))),
                    });
                }
                ["top", number] => question.top = Some(number.parse().map_err(|_| wrong("After \"top\" comes a number"))?),
                [] => {}
                _ => return Err(wrong(format!("\"{}\" is not known. After a bar comes \"group by folder\" or \"top 20\"", command.trim()))),
            }
        }
        Ok(question)
    }

}

/// Of a recording. The slower ones are only looked for if somebody wants to know.
struct Facts<'a> {
    recordings: &'a Recordings<'a>,
    recording: &'a Recording,
    book: &'a Arc<Book>,
    found: OnceCell<Findings>,
    run: OnceCell<Run>,
    contacts: OnceCell<Vec<(String, String)>>,
}

impl Facts<'_> {
    fn found(&self) -> &Findings {
        self.found.get_or_init(|| self.recordings.timeline(&self.recording.id).ok().and_then(|timeline| timeline.findings(self.book)).unwrap_or_default())
    }

    fn run(&self) -> &Run {
        self.run.get_or_init(|| self.recordings.timeline_folder(&self.recording.id).ok().and_then(|folder| store::read_json(&folder.with_file_name("run.json")).ok()).unwrap_or_default())
    }

    /// Names and addresses.
    fn contacts(&self) -> &[(String, String)] {
        self.contacts.get_or_init(|| {
            let seen = self.recordings.activity(&self.recording.id).unwrap_or_default();
            seen.contacts.into_iter().map(|contact| (contact.host.unwrap_or_default(), contact.address)).chain(self.run().requests.iter().map(|request| (request.host.clone(), request.address.clone()))).collect()
        })
    }

    fn fits(&self, field: &str, wanted: &str) -> bool {
        let pattern = Pattern::new(wanted);
        let recording = self.recording;
        // A name with everything below it.
        let below = |host: &str| !host.is_empty() && (pattern.is_wild() && pattern.fits(host) || host.eq_ignore_ascii_case(wanted) || host.to_lowercase().ends_with(&format!(".{}", wanted.to_lowercase())));
        match field {
            "recording" => pattern.fits(&recording.name),
            "tag" => recording.tags.iter().any(|tag| pattern.fits(tag)) || self.found().findings.iter().flat_map(|finding| &finding.labels).any(|label| pattern.fits(label)),
            "in" => pattern.fits(if recording.sandbox.is_some() { "sandbox" } else { "pc" }),
            "sha256" => recording.sandbox.as_ref().is_some_and(|run| !run.sha256.is_empty() && pattern.fits(&run.sha256)),
            "family" => self.found().findings.iter().any(|finding| !finding.family.is_empty() && pattern.fits(&finding.family)),
            "technique" => self.found().findings.iter().flat_map(|finding| &finding.techniques).any(|technique| pattern.fits(&technique.id) || pattern.fits(&technique.name)),
            "url" => self.run().requests.iter().any(|request| pattern.fits(&request.url)),
            "domain" => self.contacts().iter().any(|(host, _)| below(host)),
            "ip" => self.contacts().iter().any(|(_, address)| if pattern.is_wild() { pattern.fits(address) } else { address == wanted }),
            "wallet" => self.run().clues.iter().any(|clue| clue.kind == ClueKind::Wallet && pattern.fits(&clue.value)),
            "from" => day(wanted).is_some_and(|day| recording.started >= day),
            "to" => day(wanted).is_some_and(|day| recording.started < day + 86_400),
            _ => amount(wanted).is_some_and(|(least, most)| (least..=most).contains(&u64::from(self.found().score))),
        }
    }
}

impl Case {
    fn wants(&self, facts: &Facts) -> bool {
        self.about.iter().enumerate().all(|(place, (field, piece))| {
            if piece.is_not {
                return !facts.fits(field, &piece.text);
            }
            // Those that say the same thing are asked together, with the first of them.
            let same = |(other, piece): &&(String, Piece)| other == field && !piece.is_not;
            self.about[..place].iter().any(|other| same(&other)) || self.about.iter().filter(same).any(|(_, piece)| facts.fits(field, &piece.text))
        })
    }
}

/// "2026-12-30" in seconds since 1970, by the clock of the world.
fn day(text: &str) -> Option<u64> {
    let mut parts = text.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if parts.next().is_some() || !(1970..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Years that begin in March have their extra day at the end.
    let (year, month) = if month <= 2 { (year - 1, month + 9) } else { (year, month - 3) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (153 * month + 2) / 5 + day - 1 - 719_468;
    u64::try_from(days * 86_400).ok()
}

/// Without its port. Only for things that are asked over the network.
fn host(target: &str) -> &str {
    target.rsplit_once(':').filter(|(host, port)| port.parse::<u16>().is_ok() && (!host.contains(':') || host.starts_with('['))).map_or(target, |(host, _)| host.trim_matches(['[', ']']))
}

fn ending(name: &str) -> &str {
    name.rsplit_once('.').filter(|(before, end)| !before.is_empty() && end.len() <= 10 && end.chars().all(char::is_alphanumeric)).map_or("", |(_, end)| end)
}

/// What a step belongs to. Nothing if it has no such thing.
fn belongs(by: By, slot: &Slot, names: &Names, recording: &str) -> Option<String> {
    let target = || names.texts.get(slot.target as usize).map(|text| &**text).filter(|text| !text.is_empty());
    let (folder, name) = target().map_or(("", ""), |target| target.rsplit_once('\\').unwrap_or(("", target)));
    let has_path = matches!(slot.action().group(), Group::Files | Group::Registry | Group::Modules) || slot.action() == Action::StartedProcess;
    let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    match by {
        By::Folder => some(folder).filter(|_| has_path),
        By::Path => some(target()?),
        By::Name => some(name).filter(|_| has_path),
        By::Type => some(&ending(name).to_lowercase()).filter(|_| has_path),
        By::Process => some(&names.about.processes.get(usize::from(slot.process))?.name),
        By::Action => some(&name_of(slot.action())),
        By::Kind => some(&name_of(slot.action().group())),
        By::Host => some(host(target()?)).filter(|_| slot.action().group() == Group::Network),
        By::Recording => some(recording),
    }
}

#[derive(Default)]
struct Pile {
    name: String,
    steps: usize,
    size: u64,
    targets: HashSet<String>,
    recordings: Vec<String>,
}

/// Looks through all finished recordings, the newest first.
pub fn ask(setup: &Setup, book: &Arc<Book>, text: &str) -> io::Result<(Asked, Answer)> {
    let question = Question::read(text)?;
    let recordings = Recordings::new(setup);
    let mut asked = Asked { steps: 0, searched: 0, fitting: 0, skipped: 0, by: question.by, is_cut: false };
    let (mut hits, mut piles): (Vec<Hit>, HashMap<String, Pile>) = (Vec::new(), HashMap::new());
    for recording in recordings.list()?.into_iter().filter(|recording| recording.stage == Stage::Finished) {
        let facts = Facts { recordings: &recordings, recording: &recording, book, found: OnceCell::new(), run: OnceCell::new(), contacts: OnceCell::new() };
        let cases: Vec<&Case> = question.cases.iter().filter(|case| case.wants(&facts)).collect();
        if cases.is_empty() {
            continue;
        }
        let Ok(timeline) = recordings.timeline(&recording.id) else {
            asked.skipped += 1;
            continue;
        };
        if cases.iter().any(|case| pieces(&case.search).iter().any(|piece| piece.text.to_lowercase().starts_with("finding:"))) {
            timeline.findings(book);
        }
        asked.searched += 1;
        let before = asked.steps;
        // Most steps of a recording share few things, and turning those into text takes the time.
        let mut known: HashMap<(u32, u16, u8), Option<String>> = HashMap::new();
        // A step that fits several of them counts once.
        let mut counted: HashSet<usize> = HashSet::new();
        for case in &cases { timeline.each(&Query { search: case.search.clone(), ..Query::default() }, |step, slot, names| {
            if cases.len() > 1 && !counted.insert(step) {
                return;
            }
            asked.steps += 1;
            if let Some(by) = question.by {
                let short = match by {
                    By::Process => (0, slot.process, 0),
                    By::Action | By::Kind => (0, 0, slot.action),
                    By::Recording => (0, 0, 0),
                    _ => (slot.target, 0, slot.action),
                };
                let Some(name) = known.entry(short).or_insert_with(|| belongs(by, slot, names, &recording.name)) else { return };
                let key = name.to_lowercase();
                if piles.len() >= MOST_GROUPS && !piles.contains_key(&key) {
                    asked.is_cut = true;
                    return;
                }
                let pile = piles.entry(key).or_insert_with(|| Pile { name: name.clone(), ..Pile::default() });
                pile.steps += 1;
                pile.size = pile.size.saturating_add(slot.amount_in_bytes());
                if pile.targets.len() < 1_000_000
                    && let Some(target) = names.texts.get(slot.target as usize)
                    && !pile.targets.contains(&**target)
                {
                    pile.targets.insert(target.to_string());
                }
                if pile.recordings.last() != Some(&recording.id) {
                    pile.recordings.push(recording.id.clone());
                }
            } else if hits.len() < MOST_HITS {
                let text = |place: u32| names.texts.get(place as usize).map(|text| text.to_string()).unwrap_or_default();
                hits.push(Hit {
                    recording: recording.id.clone(), name: recording.name.clone(), step, time: slot.time / (PER_SECOND / 1_000_000),
                    process: names.about.processes.get(usize::from(slot.process)).map(Participant::label).unwrap_or_default(), action: slot.action(), target: text(slot.target), note: text(slot.note), size: slot.amount_in_bytes(),
                });
            } else {
                asked.is_cut = true;
            }
        }); }
        asked.fitting += usize::from(asked.steps > before);
    }
    if question.by.is_none() {
        hits.truncate(question.top.unwrap_or(usize::MAX));
        return Ok((asked, Answer::Hits(hits)));
    }
    let names: HashMap<String, String> = recordings.list()?.into_iter().map(|recording| (recording.id, recording.name)).collect();
    let mut bundles: Vec<Bundle> = piles.into_values().map(|pile| Bundle {
        name: pile.name, steps: pile.steps, targets: pile.targets.len(), size: pile.size,
        recordings: pile.recordings.iter().filter_map(|id| names.get(id).cloned()).collect(),
    }).collect();
    bundles.sort_by(|a, b| b.steps.cmp(&a.steps).then_with(|| a.name.cmp(&b.name)));
    bundles.truncate(question.top.unwrap_or(usize::MAX));
    Ok((asked, Answer::Bundles(bundles)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_are_understood() {
        let read = |text| Question::read(text);
        let question = read(r#"process:setup.exe action:write path:"*a|b.dll" -tag:old | group by Folder | top 5"#).unwrap();
        let [case] = question.cases.as_slice() else { panic!("{question:?}") };
        assert_eq!((case.search.as_str(), question.by, question.top), ("process:setup.exe action:write path:*a|b.dll", Some(By::Folder), Some(5)));
        assert_eq!(case.about, [("tag".to_owned(), Piece { text: "old".into(), is_not: true })]);
        assert_eq!(read("").unwrap().cases, [Case::default()]);
        let both = read("tag:stealer AND NOT domain:fern.example a OR family:x NOT b").unwrap();
        assert_eq!(both.cases.iter().map(|case| (case.search.as_str(), case.about.len(), case.about.last().unwrap().1.is_not)).collect::<Vec<_>>(), [("a", 2, true), ("-b", 1, false)]);
        for text in ["a | group by colour", "a | sort", "a | top many", "from:yesterday", "to:2026-13-01"] {
            assert!(read(text).is_err(), "{text}");
        }
    }

    #[test]
    fn days_are_counted() {
        assert_eq!([day("1970-01-01"), day("2000-02-29"), day("2026-12-31"), day("2026-1")], [Some(0), Some(951_782_400), Some(1_798_675_200), None]);
    }

    #[test]
    fn ports_do_not_belong_to_a_host() {
        for (target, wanted) in [("10.0.0.2:443", "10.0.0.2"), ("[fe80::1]:80", "fe80::1"), ("fe80::1", "fe80::1"), ("host.example", "host.example")] {
            assert_eq!(host(target), wanted);
        }
    }
}
