//! Rules in the Sigma format. Residue's own findings are written in it too, with the names of steps as fields.
//! What a rule asks for and nobody here knows is neither true nor false, so it can never cause a finding by itself.

use std::{borrow::Cow, cell::OnceCell, collections::BTreeSet, net::IpAddr};

use base64::Engine;
use regex::Regex;
use residue_core::{path, steps::Action};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    #[default]
    Info,
    Low,
    Medium,
    High,
    Critical,
}

impl Level {
    pub fn from_name(name: &str) -> Self {
        match name.to_lowercase().as_str() {
            "critical" => Self::Critical,
            "high" => Self::High,
            "medium" => Self::Medium,
            "low" => Self::Low,
            _ => Self::Info,
        }
    }
}

/// What the version information of a program says about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Product {
    pub original: String,
    pub description: String,
    pub product: String,
    pub company: String,
}

/// One step with everything around it that a rule may ask for.
#[derive(Clone, Copy)]
pub struct Seen<'a> {
    pub action: Action,
    pub target: &'a str,
    pub note: &'a str,
    pub amount: u64,
    pub is_ok: bool,
    /// The program that did it, its command line, and the program that started it.
    pub process: &'a str,
    pub line: &'a str,
    pub parent: &'a str,
    pub parent_line: &'a str,
    /// The program that something was done to.
    pub other: &'a str,
    /// What was written into a value, where that is known, or the name of an address.
    pub data: &'a str,
    /// The app made this file itself, a moment ago.
    pub is_made: bool,
    pub product: &'a dyn Fn(&str) -> Product,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Field {
    Action,
    Kind,
    Target,
    Note,
    /// Key and value as one path.
    Value,
    Data,
    Amount,
    IsOk,
    Process,
    Line,
    Parent,
    ParentLine,
    Other,
    IsMade,
    Ip,
    Port,
    IsOutgoing,
    IsIpv6,
    /// `\name` of a pipe.
    Pipe,
    Original,
    Description,
    Product,
    Company,
}

/// Lower case is needed again and again, by one rule after the other.
pub struct Ready<'a> {
    seen: Seen<'a>,
    lower: [OnceCell<String>; Field::Company as usize + 1],
}

impl<'a> From<Seen<'a>> for Ready<'a> {
    fn from(seen: Seen<'a>) -> Self {
        Self { seen, lower: Default::default() }
    }
}

impl Ready<'_> {
    pub(crate) fn action(&self) -> Action {
        self.seen.action
    }

    fn lower(&self, field: Field) -> &str {
        self.lower[field as usize].get_or_init(|| self.seen.get(field).to_lowercase())
    }
}

impl Seen<'_> {
    fn get(&self, field: Field) -> Cow<'_, str> {
        let camel = |value: Value| Cow::Owned(value.as_str().unwrap_or_default().to_owned());
        let yes = |is: bool| Cow::Borrowed(if is { "true" } else { "false" });
        let address = || self.target.rsplit_once(':').unwrap_or((self.target, ""));
        match field {
            Field::Action => camel(serde_json::to_value(self.action).unwrap_or_default()),
            Field::Kind => camel(serde_json::to_value(self.action.group()).unwrap_or_default()),
            Field::Target => self.target.into(),
            Field::Note => self.note.into(),
            Field::Value if self.note.is_empty() => self.target.into(),
            Field::Value => format!(r"{}\{}", self.target, self.note).into(),
            Field::Data => self.data.into(),
            Field::Amount => self.amount.to_string().into(),
            Field::IsOk => yes(self.is_ok),
            Field::Process => self.process.into(),
            Field::Line => self.line.into(),
            Field::Parent => self.parent.into(),
            Field::ParentLine => self.parent_line.into(),
            Field::Other => self.other.into(),
            Field::IsMade => yes(self.is_made),
            Field::Ip => address().0.trim_matches(['[', ']']).into(),
            Field::Port => address().1.into(),
            Field::IsOutgoing => yes(self.action == Action::Connected),
            Field::IsIpv6 => yes(self.target.starts_with('[')),
            Field::Pipe => self.target.strip_prefix(r"\\.\pipe").unwrap_or(self.target).into(),
            Field::Original => (self.product)(self.target).original.into(),
            Field::Description => (self.product)(self.target).description.into(),
            Field::Product => (self.product)(self.target).product.into(),
            Field::Company => (self.product)(self.target).company.into(),
        }
    }
}

/// The steps that a log source of Sigma stands for, and its names for their fields.
fn source(category: &str) -> Option<(&'static [Action], fn(&str) -> Option<Field>)> {
    use Action::*;
    Some(match category {
        "process_creation" => (&[StartedProcess], |name| match name {
            "image" => Some(Field::Target),
            "commandline" => Some(Field::Note),
            "parentimage" => Some(Field::Process),
            "parentcommandline" => Some(Field::Line),
            "grandparentimage" => Some(Field::Parent),
            "originalfilename" => Some(Field::Original),
            "description" => Some(Field::Description),
            "product" => Some(Field::Product),
            "company" => Some(Field::Company),
            _ => None,
        }),
        "file_event" | "file_creation" => (&[CreatedFile, RenamedFile, LinkedFile], |name| match name {
            "targetfilename" => Some(Field::Target),
            "sourcefilename" => Some(Field::Note),
            other => common_field(other),
        }),
        "file_change" => (&[WroteFile], |name| if name == "targetfilename" { Some(Field::Target) } else { common_field(name) }),
        "file_rename" => (&[RenamedFile], |name| match name {
            "targetfilename" => Some(Field::Target),
            "sourcefilename" => Some(Field::Note),
            other => common_field(other),
        }),
        "file_delete" | "file_delete_detected" => (&[DeletedFile], |name| if name == "targetfilename" { Some(Field::Target) } else { common_field(name) }),
        "file_access" => (&[OpenedFile, ReadFile], |name| if matches!(name, "filename" | "targetfilename") { Some(Field::Target) } else { common_field(name) }),
        "registry_event" => (&[CreatedKey, SetValue, DeletedKey, DeletedValue, RenamedKey], registry_field),
        "registry_add" => (&[CreatedKey], registry_field),
        "registry_set" => (&[SetValue], registry_field),
        "registry_delete" => (&[DeletedKey, DeletedValue], registry_field),
        "registry_rename" => (&[RenamedKey], registry_field),
        "network_connection" | "firewall" => (&[Connected, Accepted], |name| match name {
            "destinationip" | "dst_ip" => Some(Field::Ip),
            "destinationport" | "dst_port" => Some(Field::Port),
            "destinationhostname" => Some(Field::Data),
            "initiated" => Some(Field::IsOutgoing),
            "destinationisipv6" => Some(Field::IsIpv6),
            other => common_field(other),
        }),
        "dns_query" | "dns" => (&[LookedUp], |name| match name {
            "queryname" | "query" => Some(Field::Target),
            "queryresults" => Some(Field::Note),
            other => common_field(other),
        }),
        "image_load" => (&[Loaded], |name| match name {
            "imageloaded" => Some(Field::Target),
            "originalfilename" => Some(Field::Original),
            "description" => Some(Field::Description),
            "product" => Some(Field::Product),
            "company" => Some(Field::Company),
            other => common_field(other),
        }),
        "driver_load" => (&[LoadedDriver], |name| if name == "imageloaded" { Some(Field::Target) } else { common_field(name) }),
        "pipe_created" => (&[CreatedPipe], |name| if name == "pipename" { Some(Field::Pipe) } else { common_field(name) }),
        "create_remote_thread" => (&[StartedThreadThere], |name| match name {
            "sourceimage" => Some(Field::Process),
            "targetimage" => Some(Field::Other),
            "startaddress" => Some(Field::Note),
            "sourcecommandline" => Some(Field::Line),
            _ => None,
        }),
        "process_access" => (&[OpenedProcess], |name| match name {
            "sourceimage" => Some(Field::Process),
            "targetimage" => Some(Field::Other),
            "grantedaccess" => Some(Field::Note),
            "sourcecommandline" => Some(Field::Line),
            _ => None,
        }),
        "webserver" | "proxy" => (&[OpenedAddress], |name| if matches!(name, "c-uri" | "cs-uri" | "cs-uri-query" | "cs-host") { Some(Field::Target) } else if name == "cs-method" { Some(Field::Note) } else { None }),
        _ => return None,
    })
}

fn common_field(name: &str) -> Option<Field> {
    match name {
        "image" => Some(Field::Process),
        "commandline" => Some(Field::Line),
        "parentimage" => Some(Field::Parent),
        "parentcommandline" => Some(Field::ParentLine),
        _ => None,
    }
}

fn registry_field(name: &str) -> Option<Field> {
    match name {
        "targetobject" => Some(Field::Value),
        "details" => Some(Field::Data),
        "newname" => Some(Field::Note),
        other => common_field(other),
    }
}

/// The fields of Residue's own rules.
fn own_field(name: &str) -> Option<Field> {
    Some(match name {
        "action" => Field::Action,
        "kind" => Field::Kind,
        "target" | "path" => Field::Target,
        "note" => Field::Note,
        "value" => Field::Value,
        "data" => Field::Data,
        "size" => Field::Amount,
        "ok" => Field::IsOk,
        "process" => Field::Process,
        "line" => Field::Line,
        "parent" => Field::Parent,
        "other" => Field::Other,
        "made" => Field::IsMade,
        "port" => Field::Port,
        "address" => Field::Ip,
        "product" => Field::Product,
        "company" => Field::Company,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
enum Piece {
    Text(String),
    One,
    Many,
}

#[derive(Debug, Clone)]
enum Pattern {
    Equals(String),
    Contains(String),
    Starts(String),
    Ends(String),
    /// With `*` or `?` somewhere.
    Glob(Vec<Piece>),
    Regex(Regex),
    Net(IpAddr, u8),
    /// Greater or less than a number.
    Above(f64, bool),
    Below(f64, bool),
    Empty,
    Exists(bool),
    SameAs(Field),
}

/// Compares without regard to case, unless the rule wants it. `text` is in the right case already.
fn glob(pieces: &[Piece], text: &str) -> bool {
    match pieces.split_first() {
        None => text.is_empty(),
        Some((Piece::Text(wanted), rest)) => text.strip_prefix(wanted.as_str()).is_some_and(|text| glob(rest, text)),
        Some((Piece::One, rest)) => {
            let mut letters = text.chars();
            letters.next().is_some() && glob(rest, letters.as_str())
        }
        Some((Piece::Many, rest)) => match rest.first() {
            None => true,
            // Only where the next text begins. That keeps it from trying everything.
            Some(Piece::Text(next)) => text.match_indices(next.as_str()).any(|(at, _)| glob(rest, &text[at..])),
            Some(_) => text.char_indices().map(|(at, _)| at).chain([text.len()]).any(|at| glob(rest, &text[at..])),
        },
    }
}

fn is_in(net: IpAddr, bits: u8, address: IpAddr) -> bool {
    let shift = |bits: u8, all: u32| all - u32::from(bits).min(all);
    match (net, address) {
        (IpAddr::V4(net), IpAddr::V4(address)) => (net.to_bits() ^ address.to_bits()).checked_shr(shift(bits, 32)).unwrap_or(0) == 0,
        (IpAddr::V6(net), IpAddr::V6(address)) => (net.to_bits() ^ address.to_bits()).checked_shr(shift(bits, 128)).unwrap_or(0) == 0,
        _ => false,
    }
}

impl Pattern {
    fn fits(&self, text: &str, seen: &Ready) -> bool {
        match self {
            Self::Equals(wanted) => text == wanted,
            Self::Contains(wanted) => text.contains(wanted.as_str()),
            Self::Starts(wanted) => text.starts_with(wanted.as_str()),
            Self::Ends(wanted) => text.ends_with(wanted.as_str()),
            Self::Glob(pieces) => glob(pieces, text),
            Self::Regex(regex) => regex.is_match(text),
            Self::Net(net, bits) => text.parse().is_ok_and(|address| is_in(*net, *bits, address)),
            Self::Above(limit, or_equal) => text.parse::<f64>().is_ok_and(|number| number > *limit || *or_equal && number == *limit),
            Self::Below(limit, or_equal) => text.parse::<f64>().is_ok_and(|number| number < *limit || *or_equal && number == *limit),
            Self::Empty => text.is_empty(),
            Self::Exists(should) => text.is_empty() != *should,
            Self::SameAs(field) => path::same(text, seen.lower(*field)),
        }
    }
}

#[derive(Debug, Clone)]
struct Check {
    /// None: any of them. That is what plain words in a rule mean.
    field: Option<Field>,
    is_known: bool,
    patterns: Vec<Pattern>,
    needs_all: bool,
    has_case: bool,
}

/// Neither true nor false if it is about something that nobody knows here.
type Truth = Option<bool>;

fn all(truths: impl IntoIterator<Item = Truth>) -> Truth {
    let mut answer = Some(true);
    for truth in truths {
        match truth {
            Some(false) => return Some(false),
            None => answer = None,
            Some(true) => {}
        }
    }
    answer
}

fn any(truths: impl IntoIterator<Item = Truth>) -> Truth {
    all(truths.into_iter().map(|truth| truth.map(|is| !is))).map(|is| !is)
}

impl Check {
    fn holds(&self, seen: &Ready) -> Truth {
        if !self.is_known {
            return None;
        }
        let fits = |field: Field| {
            let text = if self.has_case { seen.seen.get(field) } else { Cow::Borrowed(seen.lower(field)) };
            let mut each = self.patterns.iter().map(|pattern| pattern.fits(&text, seen));
            if self.needs_all { each.all(|is| is) } else { each.any(|is| is) }
        };
        Some(match self.field {
            Some(field) => fits(field),
            None => [Field::Target, Field::Note, Field::Line, Field::Data].into_iter().any(fits),
        })
    }

    /// Which answers are possible for this kind of step.
    fn possible(&self, seen: &Ready) -> u8 {
        match self.field {
            _ if !self.is_known => 4,
            Some(Field::Action | Field::Kind) => if self.holds(seen) == Some(true) { 1 } else { 2 },
            _ => 3,
        }
    }
}

/// Lists in it mean one or the other, fields next to each other must all fit.
#[derive(Debug, Clone)]
struct Selection {
    name: String,
    ways: Vec<Vec<Check>>,
}

impl Selection {
    fn holds(&self, seen: &Ready) -> Truth {
        any(self.ways.iter().map(|way| all(way.iter().map(|check| check.holds(seen)))))
    }
}

#[derive(Debug, Clone)]
enum Wish {
    Selection(usize),
    Not(Box<Wish>),
    All(Vec<Wish>),
    Any(Vec<Wish>),
}

impl Wish {
    fn holds(&self, truth: &mut dyn FnMut(usize) -> Truth) -> Truth {
        match self {
            Self::Selection(place) => truth(*place),
            Self::Not(wish) => wish.holds(truth).map(|is| !is),
            Self::All(wishes) => all(wishes.iter().map(|wish| wish.holds(truth))),
            Self::Any(wishes) => any(wishes.iter().map(|wish| wish.holds(truth))),
        }
    }

    /// Which answers are possible at all: 1 for true, 2 for false, 4 for unknown.
    fn possible(&self, of: &dyn Fn(usize) -> u8) -> u8 {
        match self {
            Self::Selection(place) => of(*place),
            Self::Not(wish) => swap(wish.possible(of)),
            Self::All(wishes) => possible_all(wishes.iter().map(|wish| wish.possible(of))),
            Self::Any(wishes) => swap(possible_all(wishes.iter().map(|wish| swap(wish.possible(of))))),
        }
    }
}

fn swap(set: u8) -> u8 {
    set & 4 | (set & 1) << 1 | (set & 2) >> 1
}

fn possible_all(sets: impl IntoIterator<Item = u8>) -> u8 {
    sets.into_iter().fold(1, |a, b| {
        let mut both = 0;
        for one in [1, 2, 4].into_iter().filter(|one| a & one != 0) {
            for other in [1, 2, 4].into_iter().filter(|other| b & other != 0) {
                both |= if one == 2 || other == 2 { 2 } else if one == 4 || other == 4 { 4 } else { 1 };
            }
        }
        both
    })
}

#[derive(Debug, Clone)]
pub struct Rule {
    pub id: String,
    pub title: String,
    pub description: String,
    pub level: Level,
    /// "T1547.001"
    pub techniques: Vec<String>,
    /// "ransomware", "stealer" and the like.
    pub labels: Vec<String>,
    /// Which steps it looks at.
    pub actions: Vec<Action>,
    /// Fields that it asks for and nobody here knows.
    pub missing: Vec<String>,
    /// Written for steps of Residue, and not for another log.
    pub is_own: bool,
    /// Only a finding once it was about so many different things.
    pub least: usize,
    /// Every amount can give another answer.
    pub uses_amount: bool,
    selections: Vec<Selection>,
    wish: Wish,
}

impl Rule {
    pub fn fits(&self, seen: &Ready) -> bool {
        self.wish.holds(&mut |place| self.selections.get(place).and_then(|selection| selection.holds(seen))) == Some(true)
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn list(value: &Value) -> Vec<&Value> {
    match value {
        Value::Array(all) => all.iter().collect(),
        one => vec![one],
    }
}

/// `*` and `?` stand for something, unless there is a `\` before them.
fn pieces(text: &str) -> Vec<Piece> {
    let mut found: Vec<Piece> = Vec::new();
    let mut letters = text.chars().peekable();
    let mut plain = String::new();
    while let Some(letter) = letters.next() {
        let special = match letter {
            '\\' if letters.peek().is_some_and(|next| matches!(next, '*' | '?')) => {
                plain.extend(letters.next());
                continue;
            }
            // Two of them stand for one, but only right before something special. Everywhere else they are what they are.
            '\\' if letters.peek() == Some(&'\\') && letters.clone().nth(1).is_some_and(|next| matches!(next, '*' | '?')) => {
                letters.next();
                plain.push('\\');
                continue;
            }
            '*' => Piece::Many,
            '?' => Piece::One,
            other => {
                plain.push(other);
                continue;
            }
        };
        if !plain.is_empty() {
            found.push(Piece::Text(std::mem::take(&mut plain)));
        }
        if !matches!((&special, found.last()), (Piece::Many, Some(Piece::Many))) {
            found.push(special);
        }
    }
    if !plain.is_empty() {
        found.push(Piece::Text(plain));
    }
    found
}

fn pattern(wanted: &str, how: Option<&str>) -> Pattern {
    let mut all = pieces(wanted);
    if matches!(how, Some("contains" | "endswith")) && !matches!(all.first(), Some(Piece::Many)) {
        all.insert(0, Piece::Many);
    }
    if matches!(how, Some("contains" | "startswith")) && !matches!(all.last(), Some(Piece::Many)) || all.is_empty() && how == Some("contains") {
        all.push(Piece::Many);
    }
    // The usual ones are much faster without looking for places.
    match all.as_slice() {
        [] => Pattern::Empty,
        [Piece::Text(text)] => Pattern::Equals(text.clone()),
        [Piece::Many, Piece::Text(text), Piece::Many] => Pattern::Contains(text.clone()),
        [Piece::Text(text), Piece::Many] => Pattern::Starts(text.clone()),
        [Piece::Many, Piece::Text(text)] => Pattern::Ends(text.clone()),
        _ => Pattern::Glob(all),
    }
}

struct Maker<'a> {
    field: &'a dyn Fn(&str) -> Option<Field>,
    missing: BTreeSet<String>,
}

impl Maker<'_> {
    fn check(&mut self, name: &str, value: &Value) -> Result<Check, String> {
        let mut parts = name.split('|');
        let name = parts.next().unwrap_or_default();
        let field = if name.is_empty() { None } else { (self.field)(&name.to_lowercase()) };
        let is_known = name.is_empty() || field.is_some();
        if !is_known {
            self.missing.insert(name.to_owned());
        }
        let (mut how, mut needs_all, mut has_case, mut windash, mut compare, mut flags) = (None, false, false, false, None, String::new());
        let mut wanted: Vec<String> = list(value).into_iter().map(text).collect();
        for part in parts {
            match part {
                "contains" | "startswith" | "endswith" => how = Some(part.to_owned()),
                "all" => needs_all = true,
                "cased" => has_case = true,
                "windash" => windash = true,
                "re" | "cidr" | "gt" | "gte" | "lt" | "lte" | "exists" | "fieldref" => compare = Some(part.to_owned()),
                "i" | "m" | "s" if compare.as_deref() == Some("re") => flags.push_str(part),
                "wide" | "utf16le" | "utf16" => wanted.iter_mut().for_each(|text| *text = text.chars().flat_map(|letter| [letter, '\0']).collect()),
                "base64" => {
                    has_case = true;
                    wanted.iter_mut().for_each(|text| *text = base64::engine::general_purpose::STANDARD_NO_PAD.encode(text.as_bytes()));
                }
                "base64offset" => {
                    has_case = true;
                    // What a text looks like in base64 depends on what stands before it.
                    wanted = wanted.iter().flat_map(|text| (0..3usize).map(move |shift| {
                        let whole = base64::engine::general_purpose::STANDARD_NO_PAD.encode([vec![0; shift], text.as_bytes().to_vec()].concat());
                        let (from, cut) = ([0, 2, 3][shift], (text.len() + shift) % 3);
                        whole[from..whole.len() - usize::from(cut != 0)].to_owned()
                    })).collect();
                }
                other => return Err(format!("It uses \"{other}\", which is not supported")),
            }
        }
        if windash {
            wanted = wanted.into_iter().flat_map(|text| match text.find(['-', '/']) {
                Some(at) => ["-", "/", "–", "—", "―"].iter().map(|dash| format!("{}{dash}{}", &text[..at], &text[at + 1..])).collect(),
                None => vec![text],
            }).collect();
        }
        let number = |text: &str| text.parse::<f64>().map_err(|_| format!("\"{text}\" is not a number"));
        let patterns = wanted.iter().zip(list(value).into_iter().cycle()).map(|(wanted, value)| Ok(match compare.as_deref() {
            Some("re") => Pattern::Regex(regex::RegexBuilder::new(wanted).case_insensitive(!has_case && flags.contains('i')).size_limit(4 << 20).build().map_err(|_| format!("\"{wanted}\" is not understood"))?),
            Some("cidr") => {
                let (net, bits) = wanted.split_once('/').ok_or_else(|| format!("\"{wanted}\" is not a network"))?;
                Pattern::Net(net.parse().map_err(|_| format!("\"{wanted}\" is not a network"))?, bits.parse().map_err(|_| format!("\"{wanted}\" is not a network"))?)
            }
            Some("gt") => Pattern::Above(number(wanted)?, false),
            Some("gte") => Pattern::Above(number(wanted)?, true),
            Some("lt") => Pattern::Below(number(wanted)?, false),
            Some("lte") => Pattern::Below(number(wanted)?, true),
            Some("exists") => Pattern::Exists(wanted.eq_ignore_ascii_case("true")),
            Some("fieldref") => Pattern::SameAs((self.field)(&wanted.to_lowercase()).ok_or_else(|| format!("There is no field {wanted}"))?),
            _ if value.is_null() => Pattern::Empty,
            _ => pattern(&if has_case { wanted.clone() } else { wanted.to_lowercase() }, how.as_deref().or(name.is_empty().then_some("contains"))),
        })).collect::<Result<Vec<_>, String>>()?;
        // Regular expressions look at the text as it is.
        Ok(Check { field, is_known, patterns, needs_all, has_case: has_case || compare.as_deref() == Some("re") })
    }

    fn way(&mut self, fields: &Map<String, Value>) -> Result<Vec<Check>, String> {
        fields.iter().map(|(name, value)| self.check(name, value)).collect()
    }

    fn selection(&mut self, name: &str, value: &Value) -> Result<Selection, String> {
        let ways = match value {
            Value::Object(fields) => vec![self.way(fields)?],
            Value::Array(all) if all.iter().all(Value::is_object) => all.iter().filter_map(Value::as_object).map(|fields| self.way(fields)).collect::<Result<_, _>>()?,
            words => vec![vec![self.check("", words)?]],
        };
        Ok(Selection { name: name.to_owned(), ways })
    }
}

/// `selection and not 1 of filter_*`
struct Reader<'a> {
    words: Vec<&'a str>,
    at: usize,
    names: Vec<&'a str>,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<&'a str> {
        self.at += 1;
        self.words.get(self.at - 1).copied()
    }
    fn is_next(&mut self, word: &str) -> bool {
        let is = self.words.get(self.at).is_some_and(|next| next.eq_ignore_ascii_case(word));
        self.at += usize::from(is);
        is
    }
    fn either(&mut self, depth: usize) -> Result<Wish, String> {
        let mut all = vec![self.both(depth)?];
        while self.is_next("or") {
            all.push(self.both(depth)?);
        }
        Ok(if all.len() == 1 { all.remove(0) } else { Wish::Any(all) })
    }
    fn both(&mut self, depth: usize) -> Result<Wish, String> {
        let mut all = vec![self.one(depth)?];
        while self.is_next("and") {
            all.push(self.one(depth)?);
        }
        Ok(if all.len() == 1 { all.remove(0) } else { Wish::All(all) })
    }
    fn one(&mut self, depth: usize) -> Result<Wish, String> {
        if depth > 50 {
            return Err("The condition is too deep".into());
        }
        if self.is_next("not") {
            return Ok(Wish::Not(Box::new(self.one(depth + 1)?)));
        }
        if self.is_next("(") {
            let inner = self.either(depth + 1)?;
            return if self.is_next(")") { Ok(inner) } else { Err("A bracket is missing in the condition".into()) };
        }
        let word = self.next().ok_or("The condition ends too early")?;
        if let Some(needs_all) = [("1", false), ("any", false), ("all", true)].iter().find(|(name, _)| word.eq_ignore_ascii_case(name)).map(|(_, all)| *all)
            && self.is_next("of")
        {
            let wanted = self.next().ok_or("The condition ends too early")?;
            let fitting: Vec<Wish> = self.names.iter().enumerate().filter(|(_, name)| match wanted.split_once('*') {
                Some((start, end)) => name.starts_with(start) && name.ends_with(end),
                None if wanted.eq_ignore_ascii_case("them") => !name.starts_with('_'),
                None => **name == wanted,
            }).map(|(place, _)| Wish::Selection(place)).collect();
            return if fitting.is_empty() { Err(format!("There is no {wanted}")) } else if needs_all { Ok(Wish::All(fitting)) } else { Ok(Wish::Any(fitting)) };
        }
        self.names.iter().position(|name| *name == word).map(Wish::Selection).ok_or_else(|| format!("There is no {word}"))
    }
}

fn condition(text: &str, names: Vec<&str>) -> Result<Wish, String> {
    let spaced = text.replace('(', " ( ").replace(')', " ) ");
    if spaced.contains('|') {
        return Err("It counts events, which is not supported".into());
    }
    let mut reader = Reader { words: spaced.split_whitespace().collect(), at: 0, names };
    let wish = reader.either(0)?;
    if reader.at < reader.words.len() { Err("The condition is not understood".into()) } else { Ok(wish) }
}

pub fn read(document: &Value) -> Result<Rule, String> {
    let field = |name: &str| document.get(name).map(text).unwrap_or_default();
    let title = field("title");
    if title.is_empty() {
        return Err("It has no title".into());
    }
    if document.get("correlation").is_some() {
        return Err("It connects other rules, which is not supported".into());
    }
    let log = document.get("logsource").ok_or("It has no logsource")?;
    let log = |name: &str| log.get(name).map(text).unwrap_or_default().to_lowercase();
    let is_own = log("product") == "residue";
    let (actions, name_of): (Vec<Action>, fn(&str) -> Option<Field>) = if is_own {
        let kind = log("category");
        let fits = |action: &&Action| kind.is_empty() || serde_json::to_value(action.group()).is_ok_and(|group| group.as_str().is_some_and(|group| group.eq_ignore_ascii_case(&kind)));
        (Action::ALL.iter().filter(fits).copied().collect(), own_field)
    } else {
        if !matches!(log("product").as_str(), "" | "windows") {
            return Err(format!("It is for {}", log("product")));
        }
        let category = log("category");
        let (actions, names) = source(&category).ok_or_else(|| format!("It needs the log \"{}\"", if category.is_empty() { log("service") } else { category }))?;
        (actions.to_vec(), names)
    };
    let detection = document.get("detection").and_then(Value::as_object).ok_or("It has no detection")?;
    let mut maker = Maker { field: &name_of, missing: BTreeSet::new() };
    let selections = detection.iter().filter(|(name, _)| !matches!(name.as_str(), "condition" | "timeframe")).map(|(name, value)| maker.selection(name, value)).collect::<Result<Vec<_>, _>>()?;
    let missing = maker.missing;
    let wishes = list(detection.get("condition").ok_or("It has no condition")?).into_iter().map(|wish| condition(&text(wish), selections.iter().map(|selection| selection.name.as_str()).collect())).collect::<Result<Vec<_>, _>>()?;
    let wish = if wishes.len() == 1 { wishes.into_iter().next() } else { Some(Wish::Any(wishes)) }.ok_or("It has no condition")?;
    // Only the steps that it can be about at all.
    let nothing = |_: &str| Product::default();
    let can_fit = |action: &Action| {
        let seen = Ready::from(Seen { action: *action, target: "", note: "", amount: 0, is_ok: true, process: "", line: "", parent: "", parent_line: "", other: "", data: "", is_made: false, product: &nothing });
        wish.possible(&|place| swap(possible_all(selections[place].ways.iter().map(|way| swap(possible_all(way.iter().map(|check| check.possible(&seen)))))))) & 1 != 0
    };
    let actions: Vec<Action> = actions.into_iter().filter(can_fit).collect();
    if actions.is_empty() {
        return Err(if missing.is_empty() { "There is no such action".into() } else { format!("It needs {}, which is not known here", missing.into_iter().collect::<Vec<_>>().join(", ")) });
    }
    let techniques = document.get("tags").map(list).unwrap_or_default().into_iter().map(text).filter_map(|tag| tag.to_lowercase().strip_prefix("attack.t").filter(|rest| rest.starts_with(|first: char| first.is_ascii_digit())).map(|rest| format!("T{rest}"))).collect();
    // "stealer" and the like. Those with a dot belong to the lists of others.
    let labels = document.get("tags").map(list).unwrap_or_default().into_iter().map(text).map(|tag| tag.trim().to_lowercase()).filter(|tag| !tag.is_empty() && !tag.contains('.') && tag.len() <= 40).collect();
    let uses_amount = selections.iter().flat_map(|selection| &selection.ways).flatten().any(|check| check.field == Some(Field::Amount));
    let least = if is_own { document.get("count").and_then(Value::as_u64).unwrap_or(1) as usize } else { 1 };
    let id = Some(field("id")).filter(|id| !id.is_empty()).unwrap_or_else(|| title.clone());
    Ok(Rule { id, title, description: field("description").trim().to_owned(), level: Level::from_name(&field("level")), techniques, labels, actions, missing: missing.into_iter().collect(), is_own, least, uses_amount, selections, wish })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(text: &str) -> Result<Rule, String> {
        read(&serde_saphyr::from_str::<Value>(text).map_err(|error| error.to_string())?)
    }

    fn seen<'a>(action: Action, target: &'a str, note: &'a str) -> Seen<'a> {
        Seen { action, target, note, amount: 5, is_ok: true, process: r"C:\Apps\setup.exe", line: "setup.exe /S", parent: "", parent_line: "", other: "", data: "", is_made: false, product: &|_| Product { original: "Cmd.Exe".into(), ..Product::default() } }
    }

    fn detection(text: &str) -> String {
        format!("title: Test\nlogsource:\n  category: process_creation\n  product: windows\ndetection:\n{text}")
    }

    #[test]
    fn understands_the_usual_rules() {
        let rule = rule(&detection("  selection_img:\n    - Image|endswith: '\\cmd.exe'\n    - OriginalFileName: 'Cmd.EXE'\n  selection_cli:\n    CommandLine|contains|all:\n      - 'whoami'\n      - '/all'\n  filter_main_x:\n    ParentImage|startswith: 'C:\\Program Files\\'\n  condition: all of selection_* and not 1 of filter_main_*\nlevel: high\ntags:\n  - attack.discovery\n  - attack.t1033")).unwrap();
        assert_eq!((rule.level, rule.techniques.as_slice(), rule.actions.as_slice()), (Level::High, ["T1033".to_owned()].as_slice(), [Action::StartedProcess].as_slice()));
        assert!(rule.fits(&seen(Action::StartedProcess, r"C:\Windows\System32\CMD.exe", "cmd /c WHOAMI /ALL").into()));
        assert!(rule.fits(&seen(Action::StartedProcess, r"C:\renamed.exe", "x whoami /all").into()), "by its original name");
        assert!(!rule.fits(&seen(Action::StartedProcess, r"C:\Windows\System32\cmd.exe", "cmd /c whoami").into()));
        assert!(!rule.fits(&Seen { process: r"C:\Program Files\App\a.exe", ..seen(Action::StartedProcess, r"C:\cmd.exe", "whoami /all") }.into()));
    }

    #[test]
    fn what_is_not_known_never_causes_a_finding() {
        let only = rule(&detection("  selection:\n    IntegrityLevel: System\n  condition: selection"));
        assert!(only.unwrap_err().contains("IntegrityLevel"));
        let filter = rule(&detection("  selection:\n    Image|endswith: a.exe\n  filter:\n    User: x\n  condition: selection and not filter"));
        assert!(filter.unwrap_err().contains("User"));
        let one_of = rule(&detection("  a:\n    Image|endswith: a.exe\n  b:\n    Hashes|contains: x\n  condition: a or b")).unwrap();
        assert_eq!(one_of.missing, ["Hashes"]);
        assert!(one_of.fits(&seen(Action::StartedProcess, r"C:\a.exe", "").into()) && !one_of.fits(&seen(Action::StartedProcess, r"C:\b.exe", "").into()));
        assert!(rule("title: x\nlogsource: {product: linux}\ndetection: {a: {b: c}, condition: a}").unwrap_err().contains("linux"));
        assert!(rule("title: x\nlogsource: {product: windows, service: security}\ndetection: {a: {EventID: 1}, condition: a}").unwrap_err().contains("security"));
        assert!(rule(&detection("  a: {Image: b}\n  condition: a | count() > 5")).unwrap_err().contains("counts"));
    }

    #[test]
    fn compares_in_every_way() {
        let holds = |check: &str, note: &str| rule(&detection(&format!("  a:\n    {check}\n  condition: a"))).unwrap().fits(&seen(Action::StartedProcess, r"C:\a.exe", note).into());
        for (check, yes, no) in [
            (r"CommandLine: 'a*c?e'", "A--cde", "a--ce"), (r"CommandLine|re: '^x\d+$'", "x42", "x4a"), (r"CommandLine|startswith: 'ab'", "ABc", "cab"), (r"CommandLine|cased|contains: 'Ab'", "xAb", "xab"),
            (r"CommandLine|windash|contains: ' -enc '", "a /enc b", "a enc b"), (r"CommandLine|contains: '\\server\share'", r"\\server\share\x", r"\server\share"), (r"CommandLine|contains: '100\%'", r"100\%", "100%"),
            (r"CommandLine|contains: 'a\*b'", "a*b", "axb"), (r"CommandLine: ''", "", "x"), (r"CommandLine|exists: true", "x", ""), (r"CommandLine|contains: ['one', 'two']", "two", "three"),
        ] {
            assert!(holds(check, yes) && !holds(check, no), "{check}");
        }
        // As in the examples of the Sigma documentation, wherever the text stands in the hidden one.
        for before in ["", "a", "ab"] {
            let hidden = base64::engine::general_purpose::STANDARD.encode(format!("{before}http://x"));
            assert!(holds("CommandLine|base64offset|contains: 'http://'", &hidden), "{before}");
        }
        assert!(!holds("CommandLine|base64offset|contains: 'http://'", "aGVsbG8gd29ybGQ="));
        let net = rule("title: x\nlogsource: {category: network_connection}\ndetection:\n  a: {DestinationIp|cidr: '10.0.0.0/8', DestinationPort: 443}\n  condition: a").unwrap();
        assert!(net.fits(&seen(Action::Connected, "10.9.8.7:443", "").into()) && !net.fits(&seen(Action::Connected, "11.0.0.1:443", "").into()) && !net.fits(&seen(Action::Connected, "10.0.0.1:80", "").into()));
    }

    #[test]
    fn own_rules_use_the_words_of_the_timeline() {
        let rule = rule("title: Wrote and ran\nlogsource: {product: residue}\ndetection:\n  a: {action: startedProcess, made: true}\n  condition: a").unwrap();
        assert_eq!(rule.actions, [Action::StartedProcess]);
        assert!(rule.fits(&Seen { is_made: true, ..seen(Action::StartedProcess, "x", "") }.into()) && !rule.fits(&seen(Action::StartedProcess, "x", "").into()));
    }

    #[test]
    fn broken_rules_say_why() {
        for (text, why) in [("a: b", "title"), ("title: x", "logsource"), ("title: x\nlogsource: {category: file_event}\ndetection: {a: {Image: b}, condition: a and}", "too early"), ("title: x\nlogsource: {category: file_event}\ndetection: {a: {Image: b}, condition: (a}", "bracket"), ("title: x\nlogsource: {category: file_event}\ndetection: {a: {Image: b}, condition: b}", "no b"), ("title: x\nlogsource: {category: file_event}\ndetection: {a: {Image|re: '('}, condition: a}", "not understood")] {
            assert!(rule(text).unwrap_err().contains(why), "{text}: {:?}", rule(text).err());
        }
    }
}
