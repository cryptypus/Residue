//! Two recordings side by side: what both did, and what only one of them did.

use std::{collections::HashMap, io, sync::Arc};

use residue_core::steps::{Action, Group};
use residue_rules::Book;
use serde::Serialize;
use ts_rs::TS;

use crate::{
    Setup,
    lists::Query,
    recording::Recordings,
    timeline::{Names, Participant, Slot, Timeline},
};

/// More different things than this are not compared.
const MOST: usize = 500_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Whose {
    Left,
    Right,
    Both,
}

/// The same thing done in one or both of them.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Difference {
    pub whose: Whose,
    /// "finding", or a kind of step.
    pub kind: String,
    /// Null for a finding.
    pub action: Option<Action>,
    /// Without what differs each time, such as the name of the user.
    pub target: String,
    pub process: String,
    /// How often.
    pub left: usize,
    pub right: usize,
    /// The first of its steps.
    pub left_step: Option<usize>,
    pub right_step: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Balance {
    pub left: usize,
    pub right: usize,
    pub both: usize,
    /// 0 to 10.
    pub left_score: u8,
    pub right_score: u8,
    pub is_cut: bool,
}

/// What is different in every run gets a star: the name of the user, numbers that are made up, and names of temporary folders.
pub(crate) fn plain(text: &str) -> String {
    let mut found = String::with_capacity(text.len());
    let mut is_after_users = false;
    for (place, part) in text.split('\\').enumerate() {
        if place > 0 {
            found.push('\\');
        }
        if is_after_users && !part.eq_ignore_ascii_case("Public") {
            found.push('*');
        } else {
            smooth(part, &mut found);
        }
        is_after_users = part.eq_ignore_ascii_case("Users") && place == 1;
    }
    found
}

/// Programs like to name pipes and locks after the number of their process, which is another one each time.
fn without_numbers(text: &str, processes: &[Participant]) -> String {
    let mut found = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(from) = rest.find(|letter: char| letter.is_ascii_digit()) {
        let digits = rest[from..].find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len() - from);
        let (before, after) = (&rest[..from], &rest[from + digits..]);
        let number = &rest[from..from + digits];
        found.push_str(before);
        // Short numbers are too common to be sure, and "x64" is a word.
        let is_own = number.len() > 2 && !found.ends_with(char::is_alphabetic) && number.parse::<u32>().is_ok_and(|number| processes.iter().any(|process| process.id == number));
        found.push_str(if is_own { "*" } else { number });
        rest = after;
    }
    found.push_str(rest);
    found
}

/// One part of a path: "is-8F2KD.tmp", "{6F2C…}", "S-1-5-21-…", "nsk3F2A.tmp", "a81bc81b".
fn smooth(part: &str, found: &mut String) {
    if part.get(..9).is_some_and(|start| start.eq_ignore_ascii_case("S-1-5-21-")) {
        // The part behind the id of the person says something, such as "_Classes".
        found.push_str("S-1-5-21-*");
        found.push_str(part.find('_').map_or("", |at| &part[at..]));
        return;
    }
    // Installers make names of a few letters with one of these endings.
    let lower = part.to_ascii_lowercase();
    if let Some(name) = lower.strip_suffix(".tmp") {
        for (start, length) in [("is-", 5), ("ns", 5), ("~df", 16), ("tmp", 4), ("msi", 4), ("wix", 4)] {
            if name.strip_prefix(start).is_some_and(|rest| (3..=length).contains(&rest.len()) && rest.bytes().all(|byte| byte.is_ascii_alphanumeric())) {
                found.push_str(&part[..start.len()]);
                found.push_str("*.tmp");
                return;
            }
        }
    }
    let is_part = |letter: char| letter.is_ascii_hexdigit();
    let mut rest = part;
    while let Some(first) = rest.chars().next() {
        let run = rest.find(|letter| !is_part(letter)).unwrap_or(rest.len());
        let (word, after) = rest.split_at(run);
        let digits = word.bytes().filter(u8::is_ascii_digit).count();
        if run == 0 {
            // A word that goes on past "abcdef" is a word, not a number.
            let end = if first.is_alphanumeric() { rest.find(|letter: char| !letter.is_alphanumeric()).unwrap_or(rest.len()) } else { first.len_utf8() };
            found.push_str(&rest[..end]);
            rest = &rest[end..];
        } else if after.chars().next().is_some_and(char::is_alphanumeric) {
            let end = rest.find(|letter: char| !letter.is_alphanumeric()).unwrap_or(rest.len());
            found.push_str(&rest[..end]);
            rest = &rest[end..];
        } else {
            // The numbers of a version are short. What is made up is long.
            if (digits == run && run >= 6) || (run >= 8 && digits > 0) {
                found.push('*');
            } else {
                found.push_str(word);
            }
            rest = after;
        }
    }
    // "{*-0000-4a1b-…}" is one thing.
    if let (Some(from), Some(to)) = (found.rfind('{'), found.rfind('}'))
        && to == found.len() - 1
        && found[from..to].matches('-').count() == 4
        && found[from + 1..to].bytes().all(|byte| byte.is_ascii_hexdigit() || byte == b'-' || byte == b'*')
    {
        found.replace_range(from..=to, "{*}");
    }
}

/// Looking and asking is done by every program all the time. What it changes, starts and contacts says what it is.
fn matters(action: Action) -> bool {
    use Action::*;
    !matches!(action, OpenedFile | OpenedKey | ReadValue | OpenedService | OpenedThread | OpenedProcess | OpenedClipboard | PausedThread | StartedThread | QueuedCall | ChangedThread | Sent | Received | ReadMemory | MadeRunnable | OpenedAddress)
}

#[derive(Default, Clone)]
struct Side {
    count: usize,
    step: Option<usize>,
}

type Same = (String, u8, String);

/// The program that was started. It is the same one in both, even if its file has the version in its name.
const MAIN: &str = "|";

struct Seen {
    target: String,
    process: String,
    sides: [Side; 2],
}

/// Adds what one of them did.
fn collect(timeline: &Timeline, side: usize, all: &mut HashMap<Same, Seen>) -> bool {
    let mut is_cut = false;
    // The same names come again and again.
    let mut known: HashMap<(u32, u32, u8, u16), Option<Same>> = HashMap::new();
    let mut counts: HashMap<Same, (Side, String)> = HashMap::new();
    let process = |slot: &Slot, names: &Names| names.about.processes.get(usize::from(slot.process)).map(|process: &Participant| process.name.clone()).unwrap_or_default();
    timeline.each(&Query::default(), |step, slot, names| {
        let action = slot.action();
        let is_named = matches!(action, Action::SetValue | Action::DeletedValue);
        let short = (slot.target, if is_named { slot.note } else { 0 }, slot.action, slot.process);
        let same = known.entry(short).or_insert_with(|| {
            let text = |place: u32| names.texts.get(place as usize).map_or("", |text| text);
            let target = text(slot.target);
            let target = if is_named { format!("{target}\\{}", if slot.note == 0 { "(Default)" } else { text(slot.note) }) } else { target.to_owned() };
            // Processes are called "app.exe 77" there, and have another number each time.
            let target = if matches!(action.group(), Group::Injection | Group::Processes) { target.rsplit_once(' ').filter(|(_, number)| number.parse::<u32>().is_ok()).map_or(target.clone(), |(name, _)| name.to_owned()) } else { target };
            (matters(action) && !target.is_empty()).then(|| (without_numbers(&plain(&target), &names.about.processes), slot.action, if slot.process == 0 { MAIN.to_owned() } else { process(slot, names).to_lowercase() }))
        });
        let Some(same) = same else { return };
        if let Some((side, _)) = counts.get_mut(same) {
            side.count += 1;
        } else if counts.len() < MOST {
            counts.insert(same.clone(), (Side { count: 1, step: Some(step) }, process(slot, names)));
        } else {
            is_cut = true;
        }
    });
    for ((target, action, by), (found, process)) in counts {
        let entry = all.entry((target.to_lowercase(), action, plain(&by))).or_insert_with(|| Seen { target, process, sides: Default::default() });
        let own = &mut entry.sides[side];
        own.count += found.count;
        own.step = own.step.into_iter().chain(found.step).min();
    }
    is_cut
}

fn row(kind: String, action: Option<Action>, target: String, process: String, [left, right]: [Side; 2]) -> Difference {
    Difference {
        whose: match (left.count, right.count) {
            (_, 0) => Whose::Left,
            (0, _) => Whose::Right,
            _ => Whose::Both,
        },
        kind, action, target, process, left: left.count, right: right.count, left_step: left.step, right_step: right.step,
    }
}

pub fn compare(setup: &Setup, book: &Arc<Book>, left: &str, right: &str) -> io::Result<(Balance, Vec<Difference>)> {
    let recordings = Recordings::new(setup);
    let timelines = [recordings.timeline(left)?, recordings.timeline(right)?];
    let mut all = HashMap::new();
    let mut is_cut = false;
    let mut scores = [0; 2];
    let mut found: HashMap<String, (String, [Side; 2])> = HashMap::new();
    for (side, timeline) in timelines.iter().enumerate() {
        is_cut |= collect(timeline, side, &mut all);
        let findings = timeline.findings(book).ok_or_else(|| io::Error::other("The rules could not be used"))?;
        scores[side] = findings.score;
        for finding in findings.findings {
            let entry = found.entry(finding.id).or_insert_with(|| (finding.title, Default::default()));
            entry.1[side] = Side { count: finding.count, step: Some(finding.step) };
        }
    }
    let mut rows: Vec<Difference> = found.into_values().map(|(title, sides)| row("finding".into(), None, title, String::new(), sides)).collect();
    rows.sort_by(|a, b| a.target.cmp(&b.target));
    let mut steps: Vec<Difference> = all.into_iter().map(|((_, action, _), seen)| {
        let action = Action::ALL[usize::from(action)];
        row(crate::lists::name_of(action.group()), Some(action), seen.target, seen.process, seen.sides)
    }).collect();
    steps.sort_by(|a, b| (a.action.map(|action| action as u8), &a.target, &a.process).cmp(&(b.action.map(|action| action as u8), &b.target, &b.process)));
    rows.append(&mut steps);
    let count = |whose| rows.iter().filter(|row| row.whose == whose).count();
    Ok((Balance { left: count(Whose::Left), right: count(Whose::Right), both: count(Whose::Both), left_score: scores[0], right_score: scores[1], is_cut }, rows))
}

#[cfg(test)]
mod tests {
    use super::{Participant, plain, without_numbers};
    use crate::timeline::Depth;

    #[test]
    fn numbers_of_processes_are_left_out() {
        let processes = [48828, 64, 443].map(|id| Participant { id, parent: 0, name: String::new(), path: String::new(), depth: Depth::Whole, unwatched: vec![], exit: None, via: None });
        for (text, wanted) in [(r"\\.\pipe\UIA_PIPE_48828_00", r"\\.\pipe\UIA_PIPE_*_00"), ("x48828", "x48828"), ("lock 148828 64", "lock 148828 64"), ("48828", "*"), ("", "")] {
            assert_eq!(without_numbers(text, &processes), wanted);
        }
    }

    #[test]
    fn what_changes_each_time_is_left_out() {
        for (text, wanted) in [
            (r"C:\Users\Sam\AppData\Local\Temp\is-8F2KD.tmp\setup.tmp", r"C:\Users\*\AppData\Local\Temp\is-*.tmp\setup.tmp"), (r"C:\Users\Public\a.txt", r"C:\Users\Public\a.txt"),
            (r"C:\a\nsk3F2A.tmp", r"C:\a\ns*.tmp"), (r"HKCU\Software\{6F2C11AA-0B1C-4D5E-8F90-A1B2C3D4E5F6}", r"HKCU\Software\{*}"), (r"C:\app\1.20.3\app-2024.dll", r"C:\app\1.20.3\app-2024.dll"),
            (r"C:\t\log-20261230.txt", r"C:\t\log-*.txt"), (r"C:\t\a81bc81b.dat", r"C:\t\*.dat"), (r"HKU\S-1-5-21-1-2-3-1001_Classes\x", r"HKU\S-1-5-21-*_Classes\x"), (r"C:\Windows\System32\kernelbase.dll", r"C:\Windows\System32\kernelbase.dll"),
            (r"C:\ä\deadbeef.dll", r"C:\ä\deadbeef.dll"), ("10.0.0.2:443", "10.0.0.2:443"), ("", ""),
        ] {
            assert_eq!(plain(text), wanted, "{text}");
        }
    }
}
