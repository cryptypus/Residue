//! The whole code of a program as one long list and as one large drawing. Only what is looked at is taken apart again.

use std::{io, sync::OnceLock};

use base64::{Engine, engine::general_purpose::STANDARD};
use rayon::prelude::*;
use residue_analyze::code::{Code, Function, Loose, Outline, Step, Wanted, Way};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::flow::{self, Flow};

/// Functions on a page, if somebody wants pages.
const PAGE: usize = 100;
const MOST_ROWS: u32 = 5000;
/// Of one piece in the drawing. The list has all of them.
const MOST_DRAWN: u32 = 400;
const MOST_LINKS: usize = 500;
/// Pieces in one drawing. More of them are other parts. Only a function that has more on its own is drawn whole.
const MOST_PIECES: usize = 2500;
/// Around the pieces of a function, and above them for its name.
const EDGE: i32 = 16;
const TITLE: i32 = 40;
const GAP: i32 = 64;

/// Which functions are shown.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
pub struct Only {
    /// By their numbers. All if there are none.
    pub picked: Vec<u32>,
    pub page: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum CodeRow {
    /// A function begins.
    Head { function: u32, name: String, address: u64, callers: u32 },
    /// The first one of a piece says so.
    #[serde(rename_all = "camelCase")]
    Step { step: Step, is_first: bool },
    /// Where a choice between many leads.
    Cases { to: Vec<u64> },
    Space,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CodeRows {
    pub rows: Vec<CodeRow>,
    pub all: u64,
    /// How many functions there are on all pages, and how many pages.
    pub functions: u32,
    pub pages: u32,
}

/// A place in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct CodePlace {
    /// On its page, if there are pages.
    pub row: u64,
    pub page: u32,
    pub function: u32,
    pub address: u64,
}

/// A function next to another one: its number, address and name.
type Named = (u32, u64, String);

/// Who calls a function, and what it calls.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Ties {
    pub name: String,
    pub address: u64,
    pub callers: Vec<Named>,
    pub calls: Vec<Named>,
}

/// Where every function is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Sheet {
    /// In base64: five numbers of four bytes for each: its own number, x, y, width and height.
    pub places: String,
    pub width: i32,
    pub height: i32,
    /// Which part this is, and how many there are.
    pub part: u32,
    pub parts: u32,
}

/// What is drawn of a function, from its top left corner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Drawn {
    pub function: u32,
    pub name: String,
    /// x, y, height, address and number of instructions.
    pub blocks: Vec<(i32, i32, i32, u64, u32)>,
    /// From which to which, why, and whether it leads back up.
    pub ways: Vec<(u32, u32, Way, bool)>,
}

pub struct Program {
    /// By their addresses.
    pub functions: Vec<Function>,
    outline: Outline,
    /// The row that each function begins at, and the end.
    rows: Vec<u64>,
    /// The other way around than the calls in the outline.
    callers: OnceLock<Vec<Vec<u32>>>,
    /// Of each function, once it is looked at.
    flows: Vec<OnceLock<Flow>>,
}

struct Shown {
    functions: Vec<u32>,
    /// The row that each one begins at, and the end.
    rows: Vec<u64>,
    all: usize,
}

fn high(steps: u32) -> i32 {
    28 + 16 * (steps.min(MOST_DRAWN) + u32::from(steps > MOST_DRAWN)) as i32
}

impl Program {
    pub fn new(code: Code) -> io::Result<Self> {
        let Code { functions, outline, .. } = code;
        if !outline.is_sound(functions.len()) || !functions.is_sorted_by_key(|function| function.address) {
            return Err(io::Error::other("It could not be read"));
        }
        let mut all = Self { rows: vec![0], flows: functions.iter().map(|_| OnceLock::new()).collect(), functions, outline, callers: OnceLock::new() };
        for function in 0..all.functions.len() {
            all.rows.push(all.rows[function] + all.rows_of(function));
        }
        Ok(all)
    }

    fn has_cases(&self, piece: usize) -> bool {
        self.outline.ways(piece).any(|(way, _)| way == Way::Case)
    }

    fn rows_in(&self, piece: usize) -> u64 {
        u64::from(self.outline.steps(piece)) + u64::from(self.has_cases(piece))
    }

    /// Its name, its instructions, and a space.
    fn rows_of(&self, function: usize) -> u64 {
        2 + self.outline.pieces(function).map(|piece| self.rows_in(piece)).sum::<u64>()
    }

    fn name(&self, address: u64) -> Option<&str> {
        self.functions.binary_search_by_key(&address, |function| function.address).ok().map(|place| self.functions[place].name.as_str())
    }

    fn shown(&self, only: &Only) -> Shown {
        let count = self.functions.len() as u32;
        let mut functions: Vec<u32> = if only.picked.is_empty() { (0..count).collect() } else { only.picked.iter().copied().filter(|function| *function < count).collect() };
        functions.sort_unstable();
        functions.dedup();
        let all = functions.len();
        if let Some(page) = only.page {
            functions = functions.into_iter().skip(page as usize * PAGE).take(PAGE).collect();
        }
        let mut rows = Vec::with_capacity(functions.len() + 1);
        rows.push(0);
        for function in &functions {
            let own = self.rows[*function as usize + 1] - self.rows[*function as usize];
            rows.push(rows.last().copied().unwrap_or(0) + own);
        }
        Shown { functions, rows, all }
    }

    /// Some rows of the list. `read` takes these instructions out of the file.
    pub fn rows(&self, only: &Only, start: u64, count: u32, read: impl FnOnce(Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>>) -> io::Result<CodeRows> {
        let shown = self.shown(only);
        let all = shown.rows.last().copied().unwrap_or(0);
        let end = start.saturating_add(count.min(MOST_ROWS).into()).min(all);
        let mut rows = Vec::new();
        let mut wanted: Vec<Wanted> = Vec::new();
        // Which rows the instructions belong to.
        let mut places: Vec<usize> = Vec::new();
        let first = shown.rows.partition_point(|row| *row <= start).saturating_sub(1);
        for (function, begin) in shown.functions[first.min(shown.functions.len())..].iter().zip(&shown.rows[first..]) {
            if *begin >= end {
                break;
            }
            let own = &self.functions[*function as usize];
            if *begin >= start {
                rows.push(CodeRow::Head { function: *function, name: own.name.clone(), address: own.address, callers: own.callers });
            }
            let mut row = begin + 1;
            for piece in self.outline.pieces(*function as usize) {
                let (steps, next) = (u64::from(self.outline.steps(piece)), row + self.rows_in(piece));
                if next > start && row < end {
                    let (from, to) = (start.max(row).min(row + steps), end.min(row + steps));
                    if from < to {
                        wanted.push(Wanted { start: self.outline.start(piece), skip: (from - row) as u32, count: (to - from) as u32 });
                        places.push(rows.len());
                        rows.resize((rows.len() as u64 + to - from) as usize, CodeRow::Space);
                    }
                    if next > row + steps && (start..end).contains(&(row + steps)) {
                        let own = self.outline.pieces(*function as usize).start;
                        rows.push(CodeRow::Cases { to: self.outline.ways(piece).filter(|(way, _)| *way == Way::Case).map(|(_, to)| self.outline.start(own + to)).collect() });
                    }
                }
                row = next;
            }
            if (start..end).contains(&row) {
                rows.push(CodeRow::Space);
            }
        }
        let found = if wanted.is_empty() { vec![] } else { read(wanted.clone())? };
        for ((part, wanted), place) in found.into_iter().zip(&wanted).zip(places) {
            for (index, loose) in part.into_iter().take(wanted.count as usize).enumerate() {
                rows[place + index] = CodeRow::Step { step: loose.tied(|address| self.name(address)), is_first: wanted.skip == 0 && index == 0 };
            }
        }
        Ok(CodeRows { rows, all, functions: shown.all as u32, pages: shown.all.div_ceil(PAGE) as u32 })
    }

    /// The next function after this row with these words in its name or in what it uses, or the place of an address.
    pub fn find(&self, only: &Only, words: &str, after: Option<u64>, read: impl FnOnce(Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>>) -> io::Result<Option<CodePlace>> {
        let shown = self.shown(&Only { page: None, ..only.clone() });
        // Pages only change how the rows are counted.
        let begins = |place: usize| if only.page.is_some() { shown.rows[place / PAGE * PAGE] } else { 0 };
        let at = |place: usize, more: u64, address: u64| CodePlace { row: shown.rows[place] - begins(place) + more, page: (place / PAGE) as u32, function: shown.functions[place], address };
        let words = words.trim().to_lowercase();
        if let Some(address) = words.strip_prefix("0x").and_then(|number| u64::from_str_radix(number, 16).ok()) {
            let Some((function, more, address)) = self.place(address, read)? else { return Ok(None) };
            return Ok(shown.functions.binary_search(&function).ok().map(|place| at(place, more, address)));
        }
        if words.is_empty() || shown.functions.is_empty() {
            return Ok(None);
        }
        let own = |place: usize| &self.functions[shown.functions[place] as usize];
        let here = after.map(|row| row + begins((only.page.unwrap_or(0) as usize * PAGE).min(shown.functions.len() - 1))).map(|row| shown.rows.partition_point(|begin| *begin <= row).saturating_sub(1).min(shown.functions.len() - 1));
        // The one that is called exactly like this comes first.
        if let Some(place) = (0..shown.functions.len()).find(|place| own(*place).name.to_lowercase() == words).filter(|place| Some(*place) != here) {
            return Ok(Some(at(place, 0, own(place).address)));
        }
        let begin = here.map_or(0, |here| here + 1);
        let fits = |place: &usize| own(*place).name.to_lowercase().contains(&words) || own(*place).uses.iter().any(|name| name.to_lowercase().contains(&words));
        Ok((begin..shown.functions.len()).chain(0..begin).find(fits).map(|place| at(place, 0, own(place).address)))
    }

    /// The function that an address is in, how many rows below its beginning, and where its instruction starts.
    fn place(&self, address: u64, read: impl FnOnce(Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>>) -> io::Result<Option<(u32, u64, u64)>> {
        if let Ok(function) = self.functions.binary_search_by_key(&address, |function| function.address) {
            return Ok(Some((function as u32, 0, address)));
        }
        // The piece that starts closest before it.
        let Some((piece, _)) = self.outline.starts().iter().enumerate().filter(|(_, start)| **start <= address).max_by_key(|(_, start)| **start) else { return Ok(None) };
        let function = self.outline.owner(piece);
        let before: u64 = 1 + (self.outline.pieces(function).start..piece).map(|piece| self.rows_in(piece)).sum::<u64>();
        if self.outline.start(piece) == address {
            return Ok(Some((function as u32, before, address)));
        }
        let steps = read(vec![Wanted { start: self.outline.start(piece), skip: 0, count: self.outline.steps(piece) }])?.pop().unwrap_or_default();
        let steps: Vec<Step> = steps.into_iter().map(|loose| loose.tied(|_| None)).collect();
        let Some(index) = steps.iter().rposition(|step| step.address <= address) else { return Ok(None) };
        // Behind the last one there may be nothing any more.
        let is_there = steps[index].address + (steps[index].bytes.len() as u64).div_ceil(2) > address;
        Ok(is_there.then(|| (function as u32, before + index as u64, steps[index].address)))
    }

    pub fn ties(&self, function: u32) -> Option<Ties> {
        let own = self.functions.get(function as usize)?;
        let callers = self.callers.get_or_init(|| {
            let mut callers = vec![vec![]; self.functions.len()];
            (0..self.functions.len()).for_each(|from| self.outline.calls(from).iter().filter(|to| **to as usize != from).for_each(|to| callers[*to as usize].push(from as u32)));
            callers
        });
        let named = |all: &[u32]| all.iter().take(MOST_LINKS).map(|other| (*other, self.functions[*other as usize].address, self.functions[*other as usize].name.clone())).collect();
        Some(Ties { name: own.name.clone(), address: own.address, callers: named(&callers[function as usize]), calls: named(self.outline.calls(function as usize)) })
    }

    fn flow(&self, function: u32) -> &Flow {
        let function = function as usize;
        self.flows[function].get_or_init(|| {
            let pieces = self.outline.pieces(function);
            let first = pieces.clone().position(|piece| self.outline.start(piece) == self.functions[function].address).unwrap_or(0);
            let heights: Vec<i32> = pieces.clone().map(|piece| high(self.outline.steps(piece))).collect();
            let ways: Vec<Vec<usize>> = pieces.map(|piece| self.outline.ways(piece).map(|(_, to)| to).collect()).collect();
            flow::lay(first, &heights, &ways)
        })
    }

    /// Functions next to each other, about as wide as a window. Similar widths share a column, so that little stays empty.
    /// It is this part, or else the one with the function `holding`, or the first.
    pub fn sheet(&self, only: &Only, part: Option<u32>, holding: Option<u32>) -> Sheet {
        let functions = self.shown(only).functions;
        let mut parts: Vec<(usize, usize)> = vec![(0, 0)];
        let mut pieces = 0;
        for (place, function) in functions.iter().enumerate() {
            let own = self.outline.pieces(*function as usize).len();
            if pieces > 0 && pieces + own > MOST_PIECES {
                parts.push((place, place));
                pieces = 0;
            }
            pieces += own;
            if let Some(last) = parts.last_mut() {
                last.1 = place + 1;
            }
        }
        let held = || { let place = functions.binary_search(&holding?).ok()?; parts.iter().position(|(_, end)| place < *end) };
        let part = part.map(|part| part as usize).or_else(held).unwrap_or(0).min(parts.len() - 1);
        let mut functions = functions[parts[part].0..parts[part].1].to_vec();
        functions.par_iter().for_each(|function| { self.flow(*function); });
        let size = |function: u32| { let flow = self.flow(function); (flow.width.max(flow::WIDE) + 2 * EDGE, flow.height + TITLE + EDGE) };
        functions.sort_by_key(|function| { let (width, height) = size(*function); (std::cmp::Reverse(width), std::cmp::Reverse(height), *function) });
        let area: f64 = functions.iter().map(|function| { let (width, height) = size(*function); f64::from(width + GAP) * f64::from(height + GAP) }).sum();
        let tallest = functions.iter().map(|function| size(*function).1).max().unwrap_or(0).max((area / 1.7).sqrt() as i32);
        let (mut x, mut y, mut wide, mut height) = (0, 0, 0, 0);
        let mut places: Vec<u8> = Vec::with_capacity(functions.len() * 20);
        for function in functions {
            let (width, high) = size(function);
            if y > 0 && y + high > tallest {
                (x, y, wide) = (x + wide + GAP, 0, 0);
            }
            [function as i32, x, y, width, high].iter().for_each(|number| places.extend(number.to_le_bytes()));
            wide = wide.max(width);
            height = height.max(y + high);
            y += high + GAP;
        }
        Sheet { places: STANDARD.encode(places), width: x + wide, height, part: part as u32, parts: parts.len() as u32 }
    }

    pub fn drawn(&self, functions: &[u32]) -> Vec<Drawn> {
        functions.iter().filter_map(|function| {
            let (own, flow) = (self.functions.get(*function as usize)?, self.flow(*function));
            let pieces = self.outline.pieces(*function as usize);
            let ways = pieces.clone().enumerate().flat_map(|(from, piece)| self.outline.ways(piece).map(move |(way, to)| (from as u32, to as u32, way)));
            Some(Drawn {
                function: *function, name: own.name.clone(),
                blocks: pieces.clone().zip(&flow.spots).map(|(piece, (x, y))| (x + EDGE, y + TITLE, high(self.outline.steps(piece)), self.outline.start(piece), self.outline.steps(piece))).collect(),
                ways: ways.zip(&flow.backs).map(|((from, to, way), is_back)| (from, to, way, *is_back)).collect(),
            })
        }).collect()
    }

    /// The instructions of some pieces in the drawing, by the numbers of their function and in it.
    pub fn steps(&self, blocks: &[(u32, u32)], read: impl FnOnce(Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>>) -> io::Result<Vec<Vec<Step>>> {
        let wanted = blocks.iter().map(|(function, block)| {
            let piece = ((*function as usize) < self.functions.len()).then(|| self.outline.pieces(*function as usize)).and_then(|mut pieces| pieces.nth(*block as usize)).ok_or_else(|| io::Error::other("There is no function there"))?;
            Ok(Wanted { start: self.outline.start(piece), skip: 0, count: self.outline.steps(piece).min(MOST_DRAWN) })
        }).collect::<io::Result<Vec<_>>>()?;
        Ok(read(wanted)?.into_iter().map(|part| part.into_iter().map(|loose| loose.tied(|address| self.name(address))).collect()).collect())
    }
}
