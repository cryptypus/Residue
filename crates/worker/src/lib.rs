//! What the app and its isolated reader say to each other: one task, and then one line for each answer.

use residue_analyze::{Clue, Mentions, Report, memory::Inlay, code::{Alike, Code, Loose, Wanted}, texts::Text};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Serialize, Deserialize)]
pub struct Task {
    /// The names of the open files, in the same order.
    pub names: Vec<String>,
    /// YARA rules: the name of their file and their text.
    pub rules: Vec<(String, String)>,
    pub wish: Wish,
    /// Not the file itself, but the one at this place inside it.
    pub inside: Vec<u32>,
    /// Opens what is locked inside.
    #[serde(default)]
    pub password: Option<String>,
}

/// What to find out about each file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wish {
    /// Only what the rules say.
    Nothing,
    Report,
    /// Programs, addresses and paths in a piece of memory.
    Memory,
    Texts,
    Functions,
    /// These instructions, once the functions are known.
    Part(Vec<Wanted>),
    /// How much the first two files have in common.
    Alike,
    Lines,
    /// The bytes themselves, from here on.
    Bytes(u64),
    /// All of them, part by part.
    Whole,
    /// Where one of these comes next, from here on.
    Find(u64, Vec<Vec<u8>>),
}

/// So many bytes are given at once.
pub const PART: usize = 1 << 20;

#[derive(Debug, Serialize, Deserialize)]
pub enum Answer {
    /// Comes first if there are rules.
    Rules { found: Vec<YaraRule>, problems: Vec<(String, String)> },
    /// It is about this file now. If nothing follows, this file has ended the reader.
    Begin(usize),
    Report(usize, Box<Report>),
    Matches(usize, Vec<Match>),
    Memory(usize, Mentions, Vec<Inlay>),
    /// Of files that were dropped, and pieces of memory.
    Clues(usize, Vec<Clue>),
    /// False if there are more.
    Texts(Vec<Text>, bool),
    Functions(Code),
    Part(Vec<Vec<Loose>>),
    Alike(Alike),
    Lines(Vec<String>, bool),
    /// In base64, and how many there are in all.
    Bytes(String, u64),
    Place(Option<u64>),
    /// What could not be done, and why.
    Failed(usize, String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct YaraRule {
    pub name: String,
    pub file: String,
    pub description: String,
    /// "high", as far as the rule says so.
    #[ts(type = "\"info\" | \"low\" | \"medium\" | \"high\" | \"critical\"")]
    pub level: String,
    /// "T1027"
    pub techniques: Vec<String>,
    /// The malware it knows by name, as far as the rule says so.
    #[serde(default)]
    pub family: String,
    /// "stealer" and the like.
    #[serde(default)]
    pub labels: Vec<String>,
}

/// A YARA rule that fits a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub rule: YaraRule,
    /// The file inside that it fits, or nothing for the file itself.
    #[serde(default)]
    pub inside: String,
    /// Where: the name in the rule, the place in the file, and what is there.
    pub places: Vec<(String, usize, String)>,
}
