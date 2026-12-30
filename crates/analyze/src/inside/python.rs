//! Python programs: the package of PyInstaller, and compiled modules.

use std::{fmt::Write, rc::Rc};

use super::{Hands, give};

const MARK: &[u8] = b"MEI\x0c\x0b\x0a\x0b\x0e";

struct Entry {
    place: usize,
    packed: usize,
    is_packed: bool,
    kind: u8,
    name: String,
}

fn four(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(*bytes.get(at..)?.first_chunk()?) as usize)
}

/// Where its list ends, where the package begins, and the place and size of the list.
pub fn package(bytes: &[u8]) -> Option<(usize, usize, usize)> {
    // A signature can come after it.
    let from = bytes.len().saturating_sub(4 << 20);
    let mark = from + bytes[from..].windows(MARK.len()).rposition(|part| part == MARK)?;
    let (size, list, length) = (four(bytes, mark + 8)?, four(bytes, mark + 12)?, four(bytes, mark + 16)?);
    // The end is 88 bytes long in all versions since 2.1.
    let start = (mark + 88).checked_sub(size)?;
    (list.checked_add(length)? <= size).then_some((start, start + list, length))
}

fn entries(bytes: &[u8]) -> Option<Vec<Entry>> {
    let (start, list, length) = package(bytes)?;
    let list = bytes.get(list..list + length)?;
    let (mut at, mut all) = (0, Vec::new());
    while let Some(size) = four(list, at).filter(|size| *size > 18) {
        let entry = list.get(at..at + size)?;
        let name = entry[18..].split(|byte| *byte == 0).next().unwrap_or_default();
        all.push(Entry { place: start + four(entry, 4)?, packed: four(entry, 8)?, is_packed: entry[16] == 1, kind: entry[17], name: String::from_utf8_lossy(name).into_owned() });
        at += size;
    }
    Some(all)
}

fn inflate(bytes: &[u8]) -> Result<Vec<u8>, String> {
    super::all_of(flate2::read::ZlibDecoder::new(bytes)).and_then(|(bytes, is_whole)| if is_whole { Ok(bytes) } else { Err("It is damaged".to_owned()) })
}

pub fn open(bytes: &[u8], hands: &mut dyn Hands) {
    let Some(entries) = entries(bytes) else { return hands.gap("The package of Python is damaged") };
    let content = |entry: &Entry| {
        let raw = bytes.get(entry.place..).and_then(|rest| rest.get(..entry.packed)).ok_or_else(|| "The package of Python is damaged".to_owned())?;
        if entry.is_packed { inflate(raw) } else { Ok(raw.to_vec()) }
    };
    // The number of the version of Python is only in its modules.
    let modules = entries.iter().find(|entry| entry.kind == b'z').and_then(|entry| content(entry).ok()).unwrap_or_default();
    let magic = modules.get(4..8).unwrap_or(&[0xa7, 0x0d, 0x0d, 0x0a]).to_vec();
    let whole = |code: &[u8]| [&magic, [0; 12].as_slice(), code].concat();
    for (index, entry) in entries.iter().enumerate() {
        if hands.is_done() {
            return;
        }
        // Scripts lie here without the first bytes of a compiled file.
        let is_code = matches!(entry.kind, b's' | b'm' | b'M');
        let name = if is_code { format!("{}.pyc", entry.name) } else { entry.name.clone() };
        if entry.kind != b'z' && entry.kind != b'o' && hands.wants(index, &name, None) {
            let found = content(entry).map(|found| if is_code && !is_compiled(&found) { whole(&found) } else { found });
            hands.take(index, found.as_deref().map_err(Clone::clone));
        }
    }
    let list = four(&modules, 8).and_then(|at| Marshal { bytes: &modules, at, refs: vec![], depth: 0 }.value());
    let modules_of = match list {
        // Newer ones are a list of pairs, and older ones name and place in turn.
        Some(Value::List(list)) if matches!(list.first(), Some(Value::Text(_))) => list.as_chunks::<2>().0.iter().map(|pair| Value::List(Rc::new(pair.to_vec()))).collect(),
        Some(Value::List(list)) => Rc::unwrap_or_clone(list),
        _ if modules.is_empty() => vec![],
        _ => return hands.gap("The modules of Python are in a list that is not known here"),
    };
    for (index, module) in modules_of.iter().enumerate() {
        if hands.is_done() {
            return;
        }
        let Value::List(pair) = module else { continue };
        let [Value::Text(name), Value::List(place)] = pair.as_slice() else { continue };
        let [_, Value::Number(at), Value::Number(size)] = place.as_slice() else { continue };
        let index = entries.len() + index;
        if *size > 0 && hands.wants(index, &format!("Modules/{}.pyc", name.replace('.', "/")), None) {
            let found = modules.get(*at as usize..).and_then(|rest| rest.get(..*size as usize)).ok_or_else(|| "It is damaged".to_owned()).and_then(inflate).map(|code| whole(&code));
            hands.take(index, found.as_deref().map_err(Clone::clone));
        }
    }
}

pub fn is_compiled(bytes: &[u8]) -> bool {
    matches!(bytes, [_, 0x0c..=0x0f, 0x0d, 0x0a, ..]) && bytes.len() > 16
}

/// "3.11"
pub fn version(bytes: &[u8]) -> Option<&'static str> {
    Some(match u16::from_le_bytes(*bytes.first_chunk()?) {
        3390..=3399 => "3.7",
        3400..=3419 => "3.8",
        3420..=3429 => "3.9",
        3430..=3449 => "3.10",
        3450..=3499 => "3.11",
        3500..=3549 => "3.12",
        3550..=3599 => "3.13",
        3600..=3649 => "3.14",
        3650..=3699 => "3.15",
        _ => return None,
    })
}

/// What a compiled module still says about itself: its functions, the names they use and their texts.
pub fn names(bytes: &[u8], hands: &mut dyn Hands) {
    let Some(version) = version(bytes) else { return hands.gap("This version of Python is not known here") };
    let mut reader = Marshal { bytes, at: 16, refs: vec![], depth: 0 };
    reader.refs.reserve(1000);
    let Some(Value::Code(code)) = reader.code_file(version) else { return hands.gap("The module of Python is damaged") };
    let mut text = String::new();
    describe(&code, 0, &mut text);
    give(hands, 0, "Names and texts.txt", text.as_bytes());
    hands.gap("Python code is shown as names and texts, not as its source");
}

fn describe(code: &Code, depth: usize, text: &mut String) {
    let space = "    ".repeat(depth);
    let _ = writeln!(text, "{space}{} (line {})", code.name, code.line);
    if !code.names.is_empty() {
        let _ = writeln!(text, "{space}    uses: {}", code.names.join(", "));
    }
    for value in &code.values {
        if let Value::Text(own) = value && !own.trim().is_empty() {
            let _ = writeln!(text, "{space}    {:?}", own.chars().take(20_000).collect::<String>());
        } else if let Value::Bytes(own) = value && !own.is_empty() {
            let _ = writeln!(text, "{space}    b\"{}\"", own.iter().take(20_000).flat_map(|byte| std::ascii::escape_default(*byte)).map(char::from).collect::<String>());
        }
    }
    for value in &code.values {
        if let Value::Code(inner) = value && depth < 40 && text.len() < 32 << 20 {
            describe(inner, depth + 1, text);
        }
    }
}

#[derive(Debug, Clone)]
struct Code {
    name: String,
    line: u32,
    names: Vec<String>,
    values: Vec<Value>,
}

#[derive(Debug, Clone)]
enum Value {
    Nothing,
    Number(i64),
    // The same value can be meant a million times, so it is only there once.
    Text(Rc<str>),
    Bytes(Rc<[u8]>),
    List(Rc<Vec<Value>>),
    Code(Box<Code>),
}

impl Value {
    fn text(&self) -> String {
        if let Self::Text(text) = self { text.to_string() } else { String::new() }
    }
}

/// Reads how Python stores values. Nothing of it is ever run.
struct Marshal<'a> {
    bytes: &'a [u8],
    at: usize,
    refs: Vec<Value>,
    depth: usize,
}

impl Marshal<'_> {
    fn part(&mut self, size: usize) -> Option<&[u8]> {
        let part = self.bytes.get(self.at..self.at.checked_add(size)?)?;
        self.at += size;
        Some(part)
    }

    fn number(&mut self) -> Option<u32> {
        self.part(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    }

    fn code_file(&mut self, version: &str) -> Option<Value> {
        // Since 3.11 there are fewer lists in it.
        let is_new = !matches!(version, "3.7" | "3.8" | "3.9" | "3.10");
        self.depth = if is_new { 0 } else { 1 << 16 };
        if version == "3.7" {
            self.depth |= 1 << 17;
        }
        self.value()
    }

    fn value(&mut self) -> Option<Value> {
        if self.depth & 0xffff > 200 || self.refs.len() > 2_000_000 {
            return None;
        }
        self.depth += 1;
        let first = *self.part(1)?.first()?;
        let (kind, is_kept) = (first & 0x7f, first & 0x80 != 0);
        let slot = self.refs.len();
        if is_kept {
            self.refs.push(Value::Nothing);
        }
        let value = match kind {
            b'N' | b'F' | b'T' | b'.' | b'S' | b'0' => Value::Nothing,
            b'i' => Value::Number(i64::from(self.number()? as i32)),
            b'I' => Value::Number(i64::from_le_bytes(*self.part(8)?.first_chunk()?)),
            b'g' => { self.part(8)?; Value::Nothing }
            b'y' => { self.part(16)?; Value::Nothing }
            b'f' => { let size = self.part(1)?[0]; self.part(size.into())?; Value::Nothing }
            b'l' => {
                let count = (self.number()? as i32).unsigned_abs() as usize;
                let sign = i32::from_le_bytes(*self.bytes.get(self.at - 4..)?.first_chunk()?).signum();
                let digits = self.part(count.checked_mul(2)?)?;
                let number = (count <= 4).then(|| digits.as_chunks::<2>().0.iter().rev().fold(0i64, |all, pair| all << 15 | i64::from(u16::from_le_bytes(*pair))));
                number.map_or(Value::Nothing, |number| Value::Number(number * i64::from(sign)))
            }
            b's' => { let size = self.number()? as usize; Value::Bytes(self.part(size)?.into()) }
            b'u' | b't' | b'a' | b'A' => { let size = self.number()? as usize; Value::Text(String::from_utf8_lossy(self.part(size)?).into()) }
            b'z' | b'Z' => { let size = self.part(1)?[0]; Value::Text(String::from_utf8_lossy(self.part(size.into())?).into()) }
            b'(' | b'[' | b'<' | b'>' | b')' => {
                let count = if kind == b')' { usize::from(self.part(1)?[0]) } else { self.number()? as usize };
                let mut all = Vec::with_capacity(count.min(1000));
                for _ in 0..count {
                    all.push(self.value()?);
                }
                Value::List(Rc::new(all))
            }
            b'{' => {
                let mut all = Vec::new();
                while self.bytes.get(self.at)? & 0x7f != b'0' {
                    all.push(self.value()?);
                    all.push(self.value()?);
                }
                self.at += 1;
                Value::List(Rc::new(all))
            }
            b':' => { let (one, two, three) = (self.value()?, self.value()?, self.value()?); Value::List(Rc::new(vec![one, two, three])) }
            b'r' => { let index = self.number()? as usize; self.refs.get(index)?.clone() }
            b'c' => self.code()?,
            _ => return None,
        };
        if is_kept && let Some(place) = self.refs.get_mut(slot) {
            // Code is only met again in damaged files.
            *place = if matches!(value, Value::Code(_)) { Value::Nothing } else { value.clone() };
        }
        self.depth -= 1;
        Some(value)
    }

    fn code(&mut self) -> Option<Value> {
        let (is_old, is_oldest) = (self.depth & 1 << 16 != 0, self.depth & 1 << 17 != 0);
        let count = match (is_old, is_oldest) { (_, true) => 5, (true, _) => 6, _ => 5 };
        for _ in 0..count {
            self.number()?;
        }
        self.value()?;
        let (values, names) = (self.value()?, self.value()?);
        // Names of variables come as three lists, or as one list with their kinds.
        for _ in 0..if is_old { 3 } else { 2 } {
            self.value()?;
        }
        self.value()?;
        let mut name = self.value()?.text();
        if !is_old {
            name = self.value()?.text();
        }
        let line = self.number()?;
        self.value()?;
        if !is_old {
            self.value()?;
        }
        let list = |value| if let Value::List(all) = value { Rc::unwrap_or_clone(all) } else { vec![] };
        Some(Value::Code(Box::new(Code { name, line, names: list(names).iter().map(Value::text).collect(), values: list(values) })))
    }
}
