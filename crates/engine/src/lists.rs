//! Every table of the window. Long lists stay here: searching, filtering, sorting and counting cover all of a list,
//! and the window gets one page at a time.

use std::{
    borrow::Cow,
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use residue_analyze::{Clue, Entry, Export, Fact, Import, Report, Resource, Section, code::{Function, Pair}, texts::Text};
use residue_core::{activity::{Activity, Contact, FileUse, KeyUse, Line}, compare::What};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use residue_rules::{Entry as Rule, Technique};

use crate::{apps::Installed, asking::{Bundle, Hit}, comparing::Difference, disassembly::Program, findings::Finding, memory::{Held, Word}, rulebook::Tried, clues::Trace, sandboxed::{Dropped, Request, Run, Touched}, places::Location, plan::Sort, recording::{Item, Listed, Stage}, search::{Pattern, choice_fits, pieces}, timeline::{Depth, Participant, Timeline as Steps}};

pub const PAGE: usize = 200;
/// A chart or menu with more choices helps nobody. The search still finds the others.
pub(crate) const MOST_CHOICES: usize = 200;
pub(crate) const BARS: u32 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum List {
    Urls,
    Addresses,
    Keys,
    Paths,
    Contents,
    Installs,
    Lines,
    UsedFiles,
    UsedKeys,
    Contacts,
    Programs,
    Changes,
    Apps,
    Places,
    Steps,
    Processes,
    Findings,
    Rules,
    Tried,
    Sections,
    Imports,
    Exports,
    Resources,
    Texts,
    Functions,
    /// The text of a file, line by line.
    Rows,
    /// Functions that two programs share.
    Alike,
    /// Code and programs that were only in memory.
    Held,
    /// Addresses and paths from memory.
    Words,
    /// What a run in the sandbox asked over the network.
    Requests,
    /// Files that were still there in its end.
    Dropped,
    /// Wallets, servers, letters and the like.
    Clues,
    /// Files that were put there for it to find.
    Baits,
    Recordings,
    /// Steps from many recordings.
    Hits,
    Bundles,
    Differences,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Filter {
    pub field: String,
    /// One of the choices, or an amount such as ">1mb", "<10" or "5-20".
    pub value: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default)]
pub struct Query {
    /// Words that all have to appear, and `field:value`.
    pub search: String,
    /// The same field twice means one or the other. Different fields must all fit.
    pub filters: Vec<Filter>,
    pub sort: Option<String>,
    pub descending: bool,
    pub start: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Row {
    /// Its place in the whole list.
    pub index: usize,
    #[ts(type = "unknown")]
    pub data: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Choice {
    pub value: String,
    pub count: usize,
}

/// How often each choice of a field appears, among everything that fits the other filters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Facet {
    pub field: String,
    pub choices: Vec<Choice>,
    /// All different ones, even if fewer are listed.
    pub different: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Timeline {
    /// Seconds that one bar stands for.
    pub step: u32,
    pub bars: Vec<usize>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct Page {
    /// Everything in the list.
    pub total: usize,
    /// What fits the search and the filters.
    pub fitting: usize,
    /// Where this page begins. Earlier than asked for if there are fewer.
    pub start: usize,
    pub rows: Vec<Row>,
    pub facets: Vec<Facet>,
    pub timeline: Option<Timeline>,
}

/// How many there are of everything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub urls: usize,
    pub addresses: usize,
    pub keys: usize,
    pub paths: usize,
    pub contents: usize,
    pub installs: usize,
    pub sections: usize,
    pub imports: usize,
    pub exports: usize,
    pub resources: usize,
    pub clues: usize,
}

/// A watch without its lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub seconds: u32,
    pub unnamed: u64,
    pub lost: u64,
    pub lines: usize,
    pub files: usize,
    pub changed_files: usize,
    pub keys: usize,
    pub changed_keys: usize,
    pub contacts: usize,
    pub hosts: usize,
    pub traffic: u64,
    pub programs: usize,
}

pub fn counts(report: &Report) -> Counts {
    let mentions = &report.mentions;
    Counts { urls: mentions.urls.len(), addresses: mentions.addresses.len(), keys: mentions.keys.len(), paths: mentions.paths.len(), contents: report.contents.len(), installs: report.installs.len(), sections: report.sections.len(), imports: report.imports.len(), exports: report.exports.len(), resources: report.resources.len(), clues: report.clues.len() }
}

pub fn overview(activity: &Activity) -> Overview {
    let hosts: HashSet<&str> = activity.contacts.iter().map(|contact| contact.host.as_deref().unwrap_or(&contact.address)).collect();
    Overview {
        seconds: activity.seconds,
        unnamed: activity.unnamed,
        lost: activity.lost,
        lines: activity.lines.len(),
        files: activity.files.len(),
        changed_files: activity.files.iter().filter(|file| file.written > 0 || file.is_new || file.is_deleted).count(),
        keys: activity.keys.len(),
        changed_keys: activity.keys.iter().filter(|key| !key.changed.is_empty() || key.is_new || key.is_deleted).count(),
        contacts: activity.contacts.len(),
        hosts: hosts.len(),
        traffic: activity.contacts.iter().map(|contact| contact.sent + contact.received).sum(),
        programs: activity.programs.len(),
    }
}

/// One field of a row.
enum Cell<'a> {
    Text(Cow<'a, str>),
    /// Few different values, which can be picked from a menu or a chart. A row can have several of them, or none.
    Choice(Vec<Cow<'a, str>>),
    Number(u64),
    /// Seconds since the start.
    Time(u32),
}

type Cells<'a> = Vec<(&'static str, Cell<'a>)>;

fn text(text: &str) -> Cell<'_> {
    Cell::Text(text.into())
}

fn choice(value: &str) -> Cell<'_> {
    Cell::Choice(if value.is_empty() { vec![] } else { vec![value.into()] })
}

/// The name that the window uses for a choice, such as "wroteFile".
pub(crate) fn name_of(value: impl Serialize) -> String {
    serde_json::to_value(value).ok().and_then(|value| value.as_str().map(str::to_owned)).unwrap_or_default()
}

fn ending(path: &str) -> Cell<'static> {
    let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
    match name.rsplit_once('.') {
        Some((before, end)) if !before.is_empty() && (1..=10).contains(&end.len()) && end.chars().all(char::is_alphanumeric) => Cell::Choice(vec![end.to_lowercase().into()]),
        _ => Cell::Choice(vec![]),
    }
}

/// A key, the value in it and the part of that value, as far as they are there.
fn full<'a>(path: &'a str, value: Option<&str>, entry: Option<&str>) -> Cow<'a, str> {
    match (value, entry) {
        (Some(value), Some(entry)) => format!("{path}\\{value}: {entry}").into(),
        (Some(value), None) => format!("{path}\\{value}").into(),
        _ => path.into(),
    }
}

fn root(key: &str) -> Cell<'_> {
    choice(key.split('\\').next().unwrap_or_default())
}

/// `>5`, `<5`, `5-20` or `5`, with kb, mb, gb or tb behind a number.
pub(crate) fn amount(value: &str) -> Option<(u64, u64)> {
    let number = |text: &str| {
        let text = text.trim().to_lowercase();
        let (digits, scale) = [("kb", 1e3), ("mb", 1e6), ("gb", 1e9), ("tb", 1e12), ("b", 1.0)].into_iter().find_map(|(unit, scale)| Some((text.strip_suffix(unit)?.trim().to_owned(), scale))).unwrap_or((text.clone(), 1.0));
        digits.parse::<f64>().ok().filter(|number| *number >= 0.0).map(|number| (number * scale) as u64)
    };
    if let Some(least) = value.strip_prefix('>') {
        Some((number(least)?.saturating_add(1), u64::MAX))
    } else if let Some(most) = value.strip_prefix('<') {
        Some((0, number(most)?.checked_sub(1)?))
    } else if let Some((least, most)) = value.split_once('-') {
        Some((number(least)?, number(most)?))
    } else {
        number(value).map(|number| (number, number))
    }
}

/// One condition on a field. `is_exact` is false for something typed by hand.
struct Wish {
    field: String,
    value: Pattern,
    range: Option<(u64, u64)>,
    is_exact: bool,
    is_not: bool,
}

impl Wish {
    fn new(field: &str, value: &str, is_exact: bool, is_not: bool) -> Self {
        Self { field: field.to_lowercase(), value: Pattern::new(value), range: amount(value), is_exact, is_not }
    }

    fn fits(&self, cell: &Cell) -> bool {
        match cell {
            Cell::Text(text) => self.value.fits(text),
            Cell::Choice(values) => values.iter().any(|value| if self.is_exact { value.to_lowercase() == self.value.wanted() } else { choice_fits(&self.field, value, &self.value) }),
            Cell::Number(number) => self.range.is_some_and(|(least, most)| (least..=most).contains(number)),
            Cell::Time(at) => self.range.is_some_and(|(least, most)| (least..=most).contains(&u64::from(*at))),
        }
    }
}

/// The search and the filters, ready to be compared with rows.
struct Sieve {
    /// And whether each must not appear.
    words: Vec<(Pattern, bool)>,
    /// Conditions on the same field stay together.
    wishes: Vec<Vec<Wish>>,
}

impl Sieve {
    fn new(query: &Query, fields: &[&str]) -> Self {
        let (mut words, mut wishes) = (Vec::new(), Vec::<Vec<Wish>>::new());
        let mut add = |wish: Wish| match wishes.iter_mut().find(|same| same[0].field == wish.field && same[0].is_not == wish.is_not) {
            Some(same) => same.push(wish),
            None => wishes.push(vec![wish]),
        };
        query.filters.iter().for_each(|filter| add(Wish::new(&filter.field, &filter.value, true, false)));
        for piece in pieces(&query.search) {
            // "https://…" has a colon too. Only names of this list's own fields are special.
            match piece.text.split_once(':') {
                Some((field, value)) if !value.is_empty() && fields.iter().any(|known| known.eq_ignore_ascii_case(field)) => add(Wish::new(field, value, false, piece.is_not)),
                _ => words.push((Pattern::new(&piece.text), piece.is_not)),
            }
        }
        Self { words, wishes }
    }

    fn has_words(&self, cells: &Cells) -> bool {
        self.words.iter().all(|(word, is_not)| is_not != &cells.iter().any(|(_, cell)| match cell {
            Cell::Text(text) => word.fits(text),
            Cell::Choice(values) => values.iter().any(|value| word.fits(value)),
            Cell::Number(_) | Cell::Time(_) => false,
        }))
    }

    /// The fields whose conditions are not met.
    fn missed<'a>(&'a self, cells: &Cells) -> Vec<&'a str> {
        self.wishes.iter().filter(|same| {
            same[0].is_not == cells.iter().any(|(field, cell)| field.eq_ignore_ascii_case(&same[0].field) && same.iter().any(|wish| wish.fits(cell)))
        }).map(|same| same[0].field.as_str()).collect()
    }
}

/// Levels have an order of their own.
fn rank(level: &str) -> Option<usize> {
    ["info", "low", "medium", "high", "critical"].iter().position(|known| *known == level)
}

fn compare(a: &Cell, b: &Cell) -> Ordering {
    match (a, b) {
        (Cell::Text(a), Cell::Text(b)) => a.to_lowercase().cmp(&b.to_lowercase()),
        (Cell::Choice(a), Cell::Choice(b)) if let ([a], [b]) = (a.as_slice(), b.as_slice()) && let (Some(a), Some(b)) = (rank(a), rank(b)) => a.cmp(&b),
        (Cell::Choice(a), Cell::Choice(b)) => a.iter().map(|value| value.to_lowercase()).cmp(b.iter().map(|value| value.to_lowercase())),
        (Cell::Number(a), Cell::Number(b)) => a.cmp(b),
        (Cell::Time(a), Cell::Time(b)) => a.cmp(b),
        _ => Ordering::Equal,
    }
}

struct Sifted {
    /// Places of everything that fits, in the order asked for.
    order: Vec<usize>,
    facets: Vec<Facet>,
    timeline: Option<Timeline>,
}

fn sift<'a, T>(items: &'a [T], query: &Query, cells: &impl Fn(&'a T) -> Cells<'a>) -> Sifted {
    let Some(first) = items.first().map(cells) else { return Sifted { order: vec![], facets: vec![], timeline: None } };
    let fields: Vec<&'static str> = first.iter().map(|(field, _)| *field).collect();
    let sieve = Sieve::new(query, &fields);
    let sorted = query.sort.as_deref().and_then(|sort| fields.iter().position(|field| *field == sort));
    let mut order: Vec<(usize, Option<Cell>)> = Vec::new();
    let mut counts: Vec<HashMap<String, usize>> = fields.iter().map(|_| HashMap::new()).collect();
    let mut times: BTreeMap<u32, usize> = BTreeMap::new();
    let mut last = 0;
    for (index, item) in items.iter().enumerate() {
        let mut row = cells(item);
        for (_, cell) in &row {
            if let Cell::Time(at) = cell {
                last = last.max(*at);
            }
        }
        if !sieve.has_words(&row) {
            continue;
        }
        let missed = sieve.missed(&row);
        // A chart shows its own other choices too, so that one can change one's mind.
        for ((field, cell), counts) in row.iter().zip(&mut counts) {
            if missed.iter().all(|other| other.eq_ignore_ascii_case(field)) {
                match cell {
                    Cell::Choice(values) => values.iter().for_each(|value| match counts.get_mut(value.as_ref()) {
                        Some(count) => *count += 1,
                        None => { counts.insert(value.to_string(), 1); }
                    }),
                    Cell::Time(at) => *times.entry(*at).or_default() += 1,
                    _ => {}
                }
            }
        }
        if missed.is_empty() {
            order.push((index, sorted.map(|place| row.swap_remove(place).1)));
        }
    }
    if sorted.is_some() {
        order.sort_by(|(_, a), (_, b)| {
            let order = a.as_ref().zip(b.as_ref()).map_or(Ordering::Equal, |(a, b)| compare(a, b));
            if query.descending { order.reverse() } else { order }
        });
    }
    let facets = first.iter().zip(counts).filter(|((_, cell), _)| matches!(cell, Cell::Choice(_))).map(|((field, _), counts)| {
        let different = counts.len();
        let mut choices: Vec<Choice> = counts.into_iter().map(|(value, count)| Choice { value, count }).collect();
        choices.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.value.cmp(&b.value)));
        choices.truncate(MOST_CHOICES);
        Facet { field: (*field).to_owned(), choices, different }
    }).collect();
    let timeline = first.iter().any(|(_, cell)| matches!(cell, Cell::Time(_))).then(|| {
        let step = last / BARS + 1;
        let mut bars = vec![0; (last / step + 1) as usize];
        times.into_iter().for_each(|(at, count)| bars[(at / step) as usize] += count);
        Timeline { step, bars }
    });
    Sifted { order: order.into_iter().map(|(index, _)| index).collect(), facets, timeline }
}

/// What to do with a list, whatever is in it.
trait Reader {
    type Out;
    fn read<'a, T: Serialize>(self, items: &'a [T], cells: impl Fn(&'a T) -> Cells<'a>) -> Self::Out;
}

struct OnePage<'q>(&'q Query);

impl Reader for OnePage<'_> {
    type Out = Page;
    fn read<'a, T: Serialize>(self, items: &'a [T], cells: impl Fn(&'a T) -> Cells<'a>) -> Page {
        let Sifted { order, facets, timeline } = sift(items, self.0, &cells);
        let start = self.0.start.min(order.len().saturating_sub(1)) / PAGE * PAGE;
        let rows = order.iter().skip(start).take(PAGE).filter_map(|index| Some(Row { index: *index, data: serde_json::to_value(&items[*index]).ok()? })).collect();
        Page { total: items.len(), fitting: order.len(), start, rows, facets, timeline }
    }
}

struct Indexes<'q>(&'q Query);

impl Reader for Indexes<'_> {
    type Out = Vec<usize>;
    fn read<'a, T: Serialize>(self, items: &'a [T], cells: impl Fn(&'a T) -> Cells<'a>) -> Vec<usize> {
        sift(items, self.0, &cells).order
    }
}

/// The rows that were picked, or everything that fits.
struct AsText<'q>(&'q Query, &'q [usize]);

impl Reader for AsText<'_> {
    type Out = String;
    fn read<'a, T: Serialize>(self, items: &'a [T], cells: impl Fn(&'a T) -> Cells<'a>) -> String {
        let picked: HashSet<usize> = self.1.iter().copied().collect();
        let mut text = String::new();
        for index in sift(items, self.0, &cells).order.into_iter().filter(|index| picked.is_empty() || picked.contains(index)) {
            let row: Vec<String> = cells(&items[index]).into_iter().map(|(_, cell)| match cell {
                Cell::Text(text) => text.replace(['\t', '\r', '\n'], " "),
                Cell::Choice(values) => values.join(", "),
                Cell::Number(number) => number.to_string(),
                Cell::Time(at) => at.to_string(),
            }).collect();
            text.push_str(row.join("\t").trim_end_matches('\t'));
            text.push_str("\r\n");
        }
        text
    }
}

/// Anything the window can show in a table. There are only a few of them, so their size does not matter.
#[allow(clippy::large_enum_variant)]
pub enum Kept {
    Report(Report),
    Activity(Activity),
    Changes(Vec<Item>),
    Apps(Vec<Installed>),
    Places(Vec<Location>),
    Timeline(Arc<Steps>),
    Findings(Vec<Finding>),
    Rules(Vec<Rule>),
    Tried(Vec<Tried>),
    Texts(Vec<Text>),
    Functions(Program),
    Rows(Vec<String>),
    Alike(Vec<Pair>),
    Run(Run),
    Recordings(Vec<Listed>),
    Hits(Vec<Hit>),
    Bundles(Vec<Bundle>),
    Differences(Vec<Difference>),
}

fn acts(is_new: bool, is_deleted: bool, is_changed: bool, is_read: bool) -> Cell<'static> {
    let all = [(is_new, "new"), (is_changed, "changed"), (is_deleted, "deleted"), (is_read && !is_changed && !is_new && !is_deleted, "read")];
    Cell::Choice(all.into_iter().filter(|(is_so, _)| *is_so).map(|(_, name)| name.into()).collect())
}

fn techniques(all: &[Technique]) -> [(&'static str, Cell<'_>); 2] {
    let mut tactics: Vec<Cow<str>> = Vec::new();
    for technique in all.iter().filter(|technique| !technique.tactic.is_empty()) {
        if !tactics.contains(&technique.tactic.as_str().into()) {
            tactics.push(technique.tactic.as_str().into());
        }
    }
    [("technique", Cell::Choice(all.iter().map(|technique| format!("{} {}", technique.id, technique.name).trim_end().to_owned().into()).collect())), ("tactic", Cell::Choice(tactics))]
}

fn finding(finding: &Finding) -> Cells<'_> {
    let mut cells = vec![("level", Cell::Choice(vec![name_of(finding.level).into()])), ("title", text(&finding.title)), ("note", text(&finding.description))];
    cells.extend(techniques(&finding.techniques));
    cells.extend([
        ("process", Cell::Choice(finding.processes.iter().map(|process| process.as_str().into()).collect())), ("target", Cell::Text(finding.targets.join(", ").into())),
        ("count", Cell::Number(finding.count as u64)), ("source", Cell::Choice(vec![name_of(finding.source).into()])),
    ]);
    cells
}

fn hex(number: u64) -> Cell<'static> {
    Cell::Text(format!("{number:#x}").into())
}

fn hundredths(number: f64) -> Cell<'static> {
    Cell::Number((number * 100.0) as u64)
}

fn function(function: &Function) -> Cells<'_> {
    vec![
        ("name", text(&function.name)), ("size", Cell::Number(function.size)), ("blocks", Cell::Number(function.blocks.into())), ("ways", Cell::Number(function.ways.into())), ("callers", Cell::Number(function.callers.into())),
        ("uses", Cell::Choice(function.uses.iter().map(|name| name.as_str().into()).collect())), ("address", hex(function.address)),
    ]
}

/// Numbers of crashes are known as hex.
fn exit_code(code: u32) -> String {
    if code > 0xffff { format!("{code:#x}") } else { code.to_string() }
}

impl Kept {
    /// None if it has no such list.
    fn read<R: Reader>(&self, list: List, reader: R) -> Option<R::Out> {
        Some(match (self, list) {
            (Self::Report(report), List::Urls) => reader.read(&report.mentions.urls, |url| {
                let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
                let host = rest.split(['/', ':', '?']).next().unwrap_or_default().to_lowercase();
                vec![("url", text(url)), ("host", Cell::Choice(vec![host.into()])), ("type", Cell::Choice(vec![scheme.to_lowercase().into()]))]
            }),
            (Self::Report(report), List::Addresses) => reader.read(&report.mentions.addresses, |address| {
                let kind = address.parse::<std::net::Ipv4Addr>().map_or("", |ip| if ip.is_loopback() { "thisPc" } else if ip.is_private() || ip.is_link_local() { "private" } else { "public" });
                vec![("address", text(address)), ("type", choice(kind))]
            }),
            (Self::Report(report), List::Keys) => reader.read(&report.mentions.keys, |key| vec![("path", text(key)), ("root", root(key))]),
            (Self::Report(report), List::Paths) => reader.read(&report.mentions.paths, |path| vec![("path", text(path)), ("type", ending(path))]),
            (Self::Report(report), List::Contents) => reader.read(&report.contents, |entry: &Entry| {
                vec![
                    ("path", text(&entry.name)), ("family", Cell::Choice(vec![name_of(entry.family).into()])), ("format", choice(&entry.kind)), ("type", ending(&entry.name)), ("size", Cell::Number(entry.size)), ("layer", Cell::Number(entry.at.len() as u64)),
                    ("reason", choice(entry.gap.as_deref().unwrap_or_default())), ("sha256", text(&entry.sha256)),
                ]
            }),
            (Self::Report(report), List::Clues) => reader.read(&report.clues, |clue: &Clue| vec![("kind", Cell::Choice(vec![name_of(clue.kind).into()])), ("text", text(&clue.value)), ("note", choice(&clue.note))]),
            (Self::Run(run), List::Clues) => reader.read(&run.clues, |trace: &Trace| {
                vec![("kind", Cell::Choice(vec![name_of(trace.kind).into()])), ("text", text(&trace.value)), ("note", choice(&trace.note)), ("source", Cell::Choice(trace.from.iter().map(|from| from.as_str().into()).collect()))]
            }),
            (Self::Run(run), List::Baits) => reader.read(&run.baits, |bait: &Touched| {
                let acts = if bait.acts.is_empty() { vec!["untouched".into()] } else { bait.acts.iter().map(|act| act.as_str().into()).collect() };
                vec![("path", text(&bait.path)), ("kind", choice(&bait.kind)), ("action", Cell::Choice(acts)), ("process", Cell::Choice(bait.by.iter().map(|process| process.as_str().into()).collect()))]
            }),
            (Self::Report(report), List::Sections) => reader.read(&report.sections, |section: &Section| {
                let rights = [(section.read, "read"), (section.write, "write"), (section.run, "run")];
                vec![
                    ("name", text(&section.name)), ("address", hex(section.address)), ("size", Cell::Number(section.size)), ("stored", Cell::Number(section.stored)), ("evenness", hundredths(section.evenness)),
                    ("rights", Cell::Choice(rights.into_iter().filter(|(is_so, _)| *is_so).map(|(_, name)| name.into()).collect())),
                ]
            }),
            (Self::Report(report), List::Imports) => reader.read(&report.imports, |import: &Import| vec![("name", text(&import.name)), ("library", choice(&import.library)), ("loaded", choice(if import.is_late { "late" } else { "atStart" })), ("address", hex(import.address))]),
            (Self::Report(report), List::Exports) => reader.read(&report.exports, |export: &Export| vec![("name", text(&export.name)), ("number", Cell::Number(export.number.into())), ("address", hex(export.address)), ("other", text(export.other.as_deref().unwrap_or_default()))]),
            (Self::Report(report), List::Resources) => reader.read(&report.resources, |resource: &Resource| {
                vec![("name", text(&resource.name)), ("kind", choice(&resource.kind)), ("format", choice(&resource.content)), ("size", Cell::Number(resource.size)), ("evenness", hundredths(resource.evenness)), ("language", Cell::Choice(vec![resource.language.to_string().into()])), ("offset", hex(resource.place))]
            }),
            (Self::Texts(texts), List::Texts) => reader.read(texts, |own: &Text| vec![("text", text(&own.value)), ("letters", choice(if own.is_wide { "wide" } else { "narrow" })), ("length", Cell::Number(own.value.chars().count() as u64)), ("offset", hex(own.place))]),
            (Self::Functions(program), List::Functions) => reader.read(&program.functions, function),
            (Self::Rows(rows), List::Rows) => reader.read(rows, |row| vec![("text", text(row))]),
            (Self::Alike(pairs), List::Alike) => reader.read(pairs, |pair: &Pair| {
                vec![("name", text(&pair.one.name)), ("other", text(&pair.other.name)), ("alike", Cell::Number(pair.alike.into())), ("size", Cell::Number(pair.one.size)), ("address", hex(pair.one.address)), ("uses", Cell::Choice(pair.one.uses.iter().map(|name| name.as_str().into()).collect()))]
            }),
            (Self::Report(report), List::Installs) => reader.read(&report.installs, |fact: &Fact| vec![("type", choice(&fact.name)), ("name", text(&fact.value))]),
            (Self::Activity(activity), List::Lines) => reader.read(&activity.lines, |line: &Line| {
                vec![("time", Cell::Time(line.at)), ("action", Cell::Choice(vec![name_of(line.what).into()])), ("process", choice(&line.process)), ("name", text(&line.name))]
            }),
            (Self::Activity(activity), List::UsedFiles) => reader.read(&activity.files, |file: &FileUse| {
                vec![
                    ("path", text(&file.path)), ("action", acts(file.is_new, file.is_deleted, file.written > 0, file.read > 0)), ("place", Cell::Choice(file.place.map(|place| name_of(place).into()).into_iter().collect())),
                    ("type", ending(&file.path)), ("written", Cell::Number(file.written)), ("read", Cell::Number(file.read)),
                ]
            }),
            (Self::Activity(activity), List::UsedKeys) => reader.read(&activity.keys, |key: &KeyUse| {
                vec![("path", text(&key.path)), ("action", acts(key.is_new, key.is_deleted, !key.changed.is_empty(), key.reads > 0)), ("values", Cell::Text(key.changed.join(", ").into())), ("root", root(&key.path)), ("reads", Cell::Number(key.reads))]
            }),
            (Self::Activity(activity), List::Contacts) => reader.read(&activity.contacts, |contact: &Contact| {
                vec![
                    ("host", choice(contact.host.as_deref().unwrap_or_default())), ("address", text(&contact.address)), ("port", Cell::Choice(vec![contact.port.to_string().into()])), ("protocol", choice(&contact.protocol)),
                    ("sent", Cell::Number(contact.sent)), ("received", Cell::Number(contact.received)),
                ]
            }),
            (Self::Activity(activity), List::Programs) => reader.read(&activity.programs, |path| vec![("path", text(path))]),
            (Self::Changes(items), List::Changes) => reader.read(items, |item: &Item| {
                let change = &item.found.change;
                let state = if item.is_back { "reverted" } else if !item.is_still_there { "gone" } else if change.what == What::Changed { "changed" } else { "here" };
                vec![
                    ("path", Cell::Text(full(&change.path, change.value.as_deref(), item.found.entry.as_deref()))), ("owner", Cell::Choice(vec![name_of(item.found.owner).into()])), ("kind", Cell::Choice(vec![name_of(change.kind).into()])), ("state", choice(state)),
                    ("role", choice(item.found.role.as_deref().unwrap_or_default())), ("certainty", Cell::Choice(item.found.certainty.map(|certainty| name_of(certainty).into()).into_iter().collect())),
                    ("action", choice(match change.what { What::Added => "new", What::Changed => "changed", What::Removed => "deleted" })), ("files", Cell::Number(change.contents as u64)), ("size", Cell::Number(change.bytes)),
                ]
            }),
            (Self::Apps(apps), List::Apps) => reader.read(apps, |app: &Installed| {
                vec![
                    ("name", text(&app.name)), ("maker", choice(app.maker.as_deref().unwrap_or_default())), ("version", text(app.version.as_deref().unwrap_or_default())), ("source", choice(if app.is_store { "store" } else { "desktop" })),
                    ("size", Cell::Number(app.bytes.unwrap_or(0))), ("folder", text(app.folder.as_deref().unwrap_or_default())),
                ]
            }),
            (Self::Places(places), List::Places) => reader.read(places, |place: &Location| {
                vec![
                    ("path", Cell::Text(full(&place.path, place.value.as_deref(), place.entry.as_deref()))), ("kind", Cell::Choice(vec![name_of(place.kind).into()])), ("role", choice(place.role.unwrap_or_default())), ("certainty", Cell::Choice(vec![name_of(place.certainty).into()])),
                    ("files", Cell::Number(place.files as u64)), ("size", Cell::Number(place.bytes)),
                ]
            }),
            (Self::Timeline(timeline), List::Processes) => reader.read(&timeline.processes(), |process: &Participant| {
                let (depth, reason) = match &process.depth {
                    Depth::Whole => ("whole", ""),
                    Depth::Joined => ("joined", ""),
                    Depth::Outside(reason) => ("outside", reason.as_str()),
                };
                vec![("path", text(&process.path)), ("id", Cell::Number(u64::from(process.id))), ("depth", choice(depth)), ("reason", choice(reason)), ("exit", Cell::Text(process.exit.map(exit_code).unwrap_or_default().into()))]
            }),
            (Self::Timeline(timeline), List::Held) => reader.read(&timeline.held(), |held: &Held| {
                vec![
                    ("process", choice(&held.process)), ("address", text(&held.address)), ("kind", Cell::Choice(vec![name_of(held.kind).into()])), ("size", Cell::Number(held.size)), ("evenness", hundredths(held.evenness)),
                    ("rights", choice(if held.can_write { "writable" } else { "fixed" })), ("source", text(&held.source)), ("rule", Cell::Choice(held.rules.iter().map(|name| name.as_str().into()).collect())), ("time", Cell::Time((held.time / 1_000_000) as u32)),
                ]
            }),
            (Self::Timeline(timeline), List::Words) => reader.read(&timeline.words_in_memory(), |word: &Word| vec![("kind", Cell::Choice(vec![name_of(word.kind).into()])), ("text", text(&word.text)), ("process", choice(&word.process))]),
            (Self::Run(run), List::Requests) => reader.read(&run.requests, |request: &Request| {
                vec![
                    ("time", Cell::Time((request.time / 1_000_000) as u32)), ("protocol", Cell::Choice(vec![name_of(request.protocol).into()])), ("host", choice(if request.host.is_empty() { &request.address } else { &request.host })), ("address", text(&request.address)),
                    ("port", Cell::Choice(vec![request.port.to_string().into()])), ("method", choice(&request.method)), ("url", text(&request.url)), ("status", Cell::Choice(request.status.iter().map(|status| status.to_string().into()).collect())),
                    ("sent", Cell::Number(request.sent)), ("received", Cell::Number(request.received)), ("format", choice(&request.kind)), ("fingerprint", choice(&request.fingerprint)), ("agent", text(&request.agent)), ("note", text(&request.note)),
                ]
            }),
            (Self::Run(run), List::Dropped) => reader.read(&run.dropped, |file: &Dropped| vec![("path", text(&file.path)), ("type", ending(&file.path)), ("size", Cell::Number(file.size)), ("state", choice(if file.is_kept { "kept" } else { "notKept" }))]),
            (Self::Findings(findings), List::Findings) => reader.read(findings, finding),
            (Self::Rules(rules), List::Rules) => reader.read(rules, |rule: &Rule| {
                let state = if rule.problem.is_some() { "broken" } else if !rule.is_on { "off" } else if rule.missing.is_empty() { "on" } else { "partly" };
                let mut cells = vec![("title", text(&rule.title)), ("level", Cell::Choice(vec![name_of(rule.level).into()])), ("source", Cell::Choice(vec![name_of(rule.source).into()])), ("state", choice(state)), ("note", text(&rule.description)), ("file", text(&rule.file))];
                cells.extend(techniques(&rule.techniques));
                cells
            }),
            (Self::Tried(tried), List::Tried) => reader.read(tried, |tried: &Tried| {
                let mut cells = finding(&tried.finding);
                cells.push(("recording", choice(&tried.name)));
                cells.push(("score", Cell::Number(u64::from(tried.score))));
                cells
            }),
            (Self::Recordings(all), List::Recordings) => reader.read(all, |listed: &Listed| {
                let (recording, summary) = (&listed.recording, listed.summary.as_ref());
                let state = if recording.stage == Stage::Started { "recording" } else if summary.is_some_and(|summary| summary.lost > 0) || recording.sandbox.as_ref().is_some_and(|run| !run.gaps.is_empty()) { "incomplete" } else { "finished" };
                let sort = recording.plan.as_ref().map(|plan| plan.sort);
                let kind = if recording.sandbox.is_some() { "sandbox" } else if sort == Some(Sort::Game) { "game" } else if sort == Some(Sort::Script) { "script" } else if sort == Some(Sort::App) || recording.is_watch { "watch" } else if recording.is_by_hand { "app" } else { "install" };
                vec![
                    ("name", text(&recording.name)), ("state", choice(state)), ("kind", choice(kind)), ("score", Cell::Number(summary.and_then(|summary| summary.score).map_or(0, u64::from))), ("findings", Cell::Number(summary.map_or(0, |summary| summary.findings as u64))),
                    ("tag", Cell::Choice(recording.tags.iter().chain(summary.iter().flat_map(|summary| &summary.labels)).map(|tag| tag.as_str().into()).collect())), ("technique", Cell::Choice(summary.iter().flat_map(|summary| &summary.techniques).map(|name| name.as_str().into()).collect())), ("malware", Cell::Choice(summary.iter().flat_map(|summary| &summary.families).map(|name| name.as_str().into()).collect())),
                    ("started", Cell::Number(recording.started)), ("seconds", Cell::Number(summary.map_or(0, |summary| summary.seconds))), ("steps", Cell::Number(summary.map_or(0, |summary| summary.steps as u64))),
                    ("size", Cell::Number(summary.map_or(0, |summary| summary.size))), ("note", text(&recording.note)), ("sha256", text(recording.sandbox.as_ref().map_or("", |run| &run.sha256))),
                ]
            }),
            (Self::Hits(hits), List::Hits) => reader.read(hits, |hit: &Hit| {
                vec![
                    ("recording", choice(&hit.name)), ("time", Cell::Number(hit.time / 1_000_000)), ("process", choice(&hit.process)), ("kind", Cell::Choice(vec![name_of(hit.action.group()).into()])), ("action", Cell::Choice(vec![name_of(hit.action).into()])),
                    ("target", text(&hit.target)), ("note", text(&hit.note)), ("size", Cell::Number(hit.size)),
                ]
            }),
            (Self::Bundles(bundles), List::Bundles) => reader.read(bundles, |bundle: &Bundle| {
                vec![("name", text(&bundle.name)), ("steps", Cell::Number(bundle.steps as u64)), ("targets", Cell::Number(bundle.targets as u64)), ("size", Cell::Number(bundle.size)), ("recordings", Cell::Number(bundle.recordings.len() as u64)), ("recording", Cell::Choice(bundle.recordings.iter().map(|name| name.as_str().into()).collect()))]
            }),
            (Self::Differences(rows), List::Differences) => reader.read(rows, |row: &Difference| {
                vec![
                    ("whose", Cell::Choice(vec![name_of(row.whose).into()])), ("kind", choice(&row.kind)), ("action", Cell::Choice(row.action.iter().map(|action| name_of(action).into()).collect())), ("target", text(&row.target)), ("process", choice(&row.process)),
                    ("left", Cell::Number(row.left as u64)), ("right", Cell::Number(row.right as u64)),
                ]
            }),
            _ => return None,
        })
    }

    pub fn page(&self, list: List, query: &Query) -> Option<Page> {
        if let (Self::Timeline(timeline), List::Steps) = (self, list) {
            return timeline.page(query);
        }
        self.read(list, OnePage(query))
    }

    /// The places of everything that fits.
    pub fn indexes(&self, list: List, query: &Query) -> Option<Vec<usize>> {
        if let (Self::Timeline(timeline), List::Steps) = (self, list) {
            return timeline.indexes(query);
        }
        self.read(list, Indexes(query))
    }

    /// One line for each row, with tabs between its fields. Only the picked ones, or all if none are.
    pub fn text(&self, list: List, query: &Query, picked: &[usize]) -> Option<String> {
        if let (Self::Timeline(timeline), List::Steps) = (self, list) {
            return timeline.text(query, picked);
        }
        self.read(list, AsText(query, picked))
    }
}

#[cfg(test)]
mod tests {
    use residue_core::activity::{Did, Place};

    use super::*;

    fn query(search: &str, filters: &[(&str, &str)]) -> Query {
        Query { search: search.into(), filters: filters.iter().map(|(field, value)| Filter { field: (*field).into(), value: (*value).into() }).collect(), ..Query::default() }
    }

    #[test]
    fn pages_search_everything_and_text_has_everything() {
        let mut report = Report::default();
        report.mentions.urls = (0..12_345).map(|number| format!("https://{}.example/{number}", if number % 2 == 0 { "even" } else { "odd" })).collect();
        let kept = Kept::Report(report);
        let page = |query: Query| kept.page(List::Urls, &query).unwrap();
        let first = page(Query::default());
        assert_eq!((first.total, first.fitting, first.start, first.rows.len()), (12_345, 12_345, 0, PAGE));
        let last = page(Query { start: usize::MAX, ..Query::default() });
        assert_eq!((last.start, last.rows.len()), (12_200, 145));
        let found = page(query("EVEN.example /12344", &[]));
        assert_eq!((found.fitting, found.rows[0].index), (1, 12_344), "it is on the last page");
        assert_eq!(page(query("https://even.example/12344", &[])).fitting, 1, "a colon in an address is nothing special");
        assert_eq!(page(query("nowhere", &[])).rows, []);
        let one = query("", &[("host", "odd.example")]);
        let odd = page(one.clone());
        assert_eq!(odd.fitting, 6172);
        assert_eq!(odd.facets[0].choices.iter().map(|choice| choice.count).collect::<Vec<_>>(), [6173, 6172], "the other choice can still be picked");
        assert_eq!(kept.indexes(List::Urls, &one).unwrap().len(), 6172);
        assert_eq!(kept.text(List::Urls, &Query::default(), &[]).unwrap().lines().count(), 12_345);
        assert_eq!(kept.text(List::Urls, &Query::default(), &[7]).unwrap(), "https://odd.example/7\todd.example\thttps\r\n");
        assert!(kept.page(List::Lines, &Query::default()).is_none());
    }

    #[test]
    fn fields_can_be_filtered_typed_and_sorted() {
        let file = |path: &str, read, written, is_new, place| FileUse { path: path.into(), place: Some(place), read, written, is_new, is_deleted: false };
        let line = |at, what, process: &str| Line { at, what, name: format!("n{at}"), process: process.into() };
        let kept = Kept::Activity(Activity {
            files: vec![file(r"C:\a b\one.txt", 10, 0, false, Place::Own), file(r"C:\two.DLL", 5_000_000, 0, false, Place::Windows), file(r"C:\three.txt", 0, 2_000, true, Place::Own)],
            lines: vec![line(200, Did::Contacted, "chrome.exe"), line(90, Did::WroteFile, "chrome.exe"), line(3, Did::WroteFile, "helper.exe")],
            ..Activity::default()
        });
        let files = |query: Query| kept.indexes(List::UsedFiles, &query).unwrap();
        assert_eq!(files(query("type:txt", &[])), [0, 2]);
        assert_eq!(files(query("action:new place:own", &[])), [2]);
        assert_eq!(files(query(r#"path:"a b""#, &[])), [0]);
        assert_eq!(files(query("read:>1mb", &[])), [1]);
        assert_eq!(files(query("path:*.txt -one", &[])), [2]);
        assert_eq!(files(query("-type:txt", &[])), [1]);
        assert_eq!(files(query("-place:own -place:windows", &[])), [] as [usize; 0]);
        assert_eq!(files(query("written:<1kb", &[])), [0, 1]);
        assert_eq!(files(query("", &[("place", "own"), ("place", "windows"), ("type", "dll")])), [1], "the same field is one or the other");
        assert_eq!(files(Query { sort: Some("read".into()), descending: true, ..Query::default() }), [1, 0, 2]);
        assert_eq!(files(Query { sort: Some("path".into()), ..Query::default() }), [0, 2, 1]);
        assert_eq!(kept.indexes(List::Lines, &query("process:chrome action:write", &[])).unwrap(), [1]);
        assert_eq!(kept.indexes(List::Lines, &query("process:chrome action:wrote", &[])).unwrap(), [1]);
        let page = kept.page(List::Lines, &query("", &[("time", "80-100")])).unwrap();
        let timeline = page.timeline.unwrap();
        assert_eq!((page.fitting, timeline.step, timeline.bars.len(), timeline.bars.iter().sum::<usize>()), (1, 4, 51, 3), "the whole time stays visible");
    }
}
