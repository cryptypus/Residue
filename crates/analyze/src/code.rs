//! Takes the code of a program apart: its functions, how each one can run, and what it calls.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use iced_x86::{Decoder, DecoderOptions, FlowControl, Formatter, FormatterOutput, FormatterTextKind, Instruction, InstructionInfoFactory, IntelFormatter, Mnemonic, OpAccess, OpKind, Register};
use object::{LittleEndian as LE, pe, read::pe::{ImageNtHeaders, ImageOptionalHeader, PeFile}};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{dotnet::Assembly, java::Class, managed::{self, Managed}, structure::{self, Import}};

const MOST_FUNCTIONS: usize = 400_000;
/// In one function. Real ones are far smaller, and code can be made to look endless.
const MOST_STEPS: usize = 60_000;
/// In all of them together. Each takes about 100 bytes of memory, and the reader has 2 GB.
const MOST_STEPS_IN_ALL: usize = 14_000_000;
const AT_ONCE: usize = 4096;
const PRINTS: usize = 48;
/// The same numbers for code that does the same.
pub type Print = [u32; PRINTS];

/// One function of a program.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Function {
    /// Its own name if it has one, or "sub_1400012a0".
    pub name: String,
    pub address: u64,
    pub size: u64,
    /// Pieces that run from their start to their end, and instructions.
    pub blocks: u32,
    pub steps: u32,
    /// Ways through it that do not depend on each other.
    pub ways: u32,
    /// How many functions call it.
    pub callers: u32,
    /// Functions of other libraries that it calls.
    pub uses: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    /// By their addresses.
    pub functions: Vec<Function>,
    pub outline: Outline,
    pub gaps: Vec<String>,
}

/// How the functions lie, in short lists. With it any part can be shown later, without taking the whole program apart again.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    /// Where the pieces of each function begin in the next two lists, and their end.
    firsts: Vec<u32>,
    starts: Vec<u64>,
    steps: Vec<u32>,
    /// The same for the ways out of each piece: the number of the other piece in its function, times four, and the kind.
    way_firsts: Vec<u32>,
    ways: Vec<u32>,
    /// And for the functions that each one calls.
    call_firsts: Vec<u32>,
    calls: Vec<u32>,
}

impl Outline {
    fn add(&mut self, pieces: &[(u64, usize, &[(Way, u64)])], calls: impl Iterator<Item = u32>) {
        if self.firsts.is_empty() {
            (self.firsts, self.way_firsts, self.call_firsts) = (vec![0], vec![0], vec![0]);
        }
        for (start, steps, next) in pieces {
            self.starts.push(*start);
            self.steps.push(*steps as u32);
            self.ways.extend(next.iter().filter_map(|(way, target)| Some((pieces.binary_search_by_key(target, |piece| piece.0).ok()? as u32) << 2 | *way as u32)));
            self.way_firsts.push(self.ways.len() as u32);
        }
        self.calls.extend(calls);
        self.firsts.push(self.starts.len() as u32);
        self.call_firsts.push(self.calls.len() as u32);
    }

    /// Whether everything in it leads to something that is there. It comes from the reader, which a hostile file may have taken over.
    pub fn is_sound(&self, functions: usize) -> bool {
        let fits = |firsts: &[u32], count: usize, all: usize| if count == 0 { all == 0 } else { firsts.len() == count + 1 && firsts[0] == 0 && firsts.is_sorted() && firsts[count] as usize == all };
        fits(&self.firsts, functions, self.starts.len()) && self.steps.len() == self.starts.len() && fits(&self.way_firsts, self.starts.len(), self.ways.len()) && fits(&self.call_firsts, functions, self.calls.len())
            && self.calls.iter().all(|other| (*other as usize) < functions)
            && (0..functions).all(|function| { let own = self.pieces(function); own.clone().all(|piece| self.ways(piece).all(|(_, to)| to < own.len())) })
    }

    pub fn pieces(&self, function: usize) -> std::ops::Range<usize> {
        self.firsts[function] as usize..self.firsts[function + 1] as usize
    }

    /// The function that a piece belongs to.
    pub fn owner(&self, piece: usize) -> usize {
        self.firsts.partition_point(|first| *first as usize <= piece).saturating_sub(1)
    }

    /// Where a piece starts.
    pub fn start(&self, piece: usize) -> u64 {
        self.starts[piece]
    }

    pub fn starts(&self) -> &[u64] {
        &self.starts
    }

    pub fn steps(&self, piece: usize) -> u32 {
        self.steps[piece]
    }

    /// Where it goes on, by the number of the piece in its function.
    pub fn ways(&self, piece: usize) -> impl Iterator<Item = (Way, usize)> + '_ {
        self.ways[self.way_firsts[piece] as usize..self.way_firsts[piece + 1] as usize].iter().map(|way| ([Way::Always, Way::Yes, Way::No, Way::Case][*way as usize & 3], (*way >> 2) as usize))
    }

    pub fn calls(&self, function: usize) -> &[u32] {
        &self.calls[self.call_firsts[function] as usize..self.call_firsts[function + 1] as usize]
    }
}

/// Why it goes on somewhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    Always,
    /// The condition is true, or it is not.
    Yes,
    No,
    /// One of many, by a number.
    Case,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Step {
    pub address: u64,
    pub bytes: String,
    pub text: String,
    /// What is at the address that is used here: a text or a name.
    pub note: Option<String>,
    /// Where it leads in this program.
    pub target: Option<u64>,
}

/// An instruction before it is known which functions there are.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Loose {
    step: Step,
    /// Where it jumps to, or what it calls.
    branch: Option<u64>,
    /// Addresses in it, what is there, and whether that is the name of a function of another library.
    places: Vec<(u64, Option<String>, bool)>,
}

impl From<Step> for Loose {
    /// It says everything already.
    fn from(step: Step) -> Self {
        Self { step, branch: None, places: vec![] }
    }
}

impl Loose {
    /// With the names of the functions.
    pub fn tied<'n>(self, name: impl Fn(u64) -> Option<&'n str>) -> Step {
        let mut step = self.step;
        if let Some(branch) = self.branch {
            step.target = Some(branch);
            if let Some(name) = name(branch) {
                step.text = format!("{} {name}", step.text.split(' ').next().unwrap_or_default());
            }
        }
        for (address, known, is_import) in self.places {
            if !is_import && let Some(name) = name(address) {
                (step.note, step.target) = (Some(name.to_owned()), Some(address));
            } else {
                step.note = known;
            }
            if step.note.is_some() {
                break;
            }
        }
        step
    }
}

/// So many instructions from the start of a piece on, after leaving some out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wanted {
    pub start: u64,
    pub skip: u32,
    pub count: u32,
}

/// Two functions that do nearly the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Pair {
    pub one: Function,
    pub other: Function,
    /// 0 to 100.
    pub alike: u8,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alike {
    pub pairs: Vec<Pair>,
    /// How much of the code of both files is in the other one. 0 to 100.
    pub share: u8,
    pub gaps: Vec<String>,
}

struct Part<'a> {
    address: u64,
    data: &'a [u8],
    can_run: bool,
}

/// A program as it lies in memory.
pub struct Image<'a> {
    base: u64,
    is_64: bool,
    parts: Vec<Part<'a>>,
    names: BTreeMap<u64, String>,
    /// Places where the address of a function of another library is kept.
    imports: HashMap<u64, String>,
    /// Functions that the program itself names, with their ends if it does.
    seeds: BTreeMap<u64, Option<u64>>,
}

impl<'a> Image<'a> {
    /// None if there is no code that can be taken apart here.
    pub fn new(bytes: &'a [u8]) -> Result<Self, String> {
        match object::FileKind::parse(bytes) {
            Ok(object::FileKind::Pe64) => Self::read::<pe::ImageNtHeaders64>(bytes, true),
            Ok(object::FileKind::Pe32) => Self::read::<pe::ImageNtHeaders32>(bytes, false),
            _ => Err("There is no code of Windows in it".into()),
        }
    }

    fn read<Pe: ImageNtHeaders>(bytes: &'a [u8], is_64: bool) -> Result<Self, String> {
        let file = PeFile::<Pe>::parse(bytes).map_err(|_| "Its structure is damaged".to_owned())?;
        match file.nt_headers().file_header().machine.get(LE) {
            pe::IMAGE_FILE_MACHINE_AMD64 | pe::IMAGE_FILE_MACHINE_I386 => {}
            _ => return Err("Only code for Intel and AMD processors is taken apart".into()),
        }
        let optional = file.nt_headers().optional_header();
        let base = optional.image_base();
        let at = |distance: u32| base.wrapping_add(distance.into());
        let table = file.section_table();
        let mut image = Self {
            base,
            is_64,
            parts: table.iter().filter_map(|section| {
                let data = section.pe_data(bytes).ok()?;
                let data = &data[..data.len().min(section.virtual_size.get(LE).max(1) as usize)];
                Some(Part { address: at(section.virtual_address.get(LE)), data, can_run: section.characteristics.get(LE) & pe::IMAGE_SCN_MEM_EXECUTE != 0 })
            }).collect(),
            names: BTreeMap::new(),
            imports: HashMap::new(),
            seeds: BTreeMap::new(),
        };
        let mut imports: Vec<Import> = Vec::new();
        structure::imports(&file, bytes, &mut imports);
        image.imports = imports.into_iter().map(|import| (import.address, if import.name.starts_with('#') { format!("{}{}", import.library, import.name) } else { import.name })).collect();
        for export in structure::exports(&file).unwrap_or_default() {
            if export.other.is_none() && image.can_run(export.address) {
                image.seeds.insert(export.address, None);
                image.names.insert(export.address, if export.name.is_empty() { format!("#{}", export.number) } else { export.name });
            }
        }
        let entry = at(optional.address_of_entry_point());
        if optional.address_of_entry_point() != 0 && image.can_run(entry) {
            image.seeds.insert(entry, None);
            image.names.entry(entry).or_insert_with(|| "entry".into());
        }
        if is_64 && let Some(list) = file.data_directories().get(pe::IMAGE_DIRECTORY_ENTRY_EXCEPTION).and_then(|directory| directory.data(bytes, &table).ok()) {
            for record in list.as_chunks::<12>().0.iter().take(MOST_FUNCTIONS + 1) {
                let number = |place: usize| u32::from_le_bytes([record[place], record[place + 1], record[place + 2], record[place + 3]]);
                let (start, end, info) = (at(number(0)), at(number(4)), at(number(8)));
                // The rest of a function that was already begun says so.
                let is_rest = number(8) & 1 != 0 || image.bytes(info, 1).is_some_and(|first| (first[0] >> 3) & 4 != 0);
                if start < end && !is_rest && image.can_run(start) {
                    image.seeds.insert(start, Some(end));
                }
            }
        }
        Ok(image)
    }

    fn rest(&self, address: u64) -> Option<&'a [u8]> {
        self.parts.iter().find_map(|part| part.data.get(usize::try_from(address.checked_sub(part.address)?).ok()?..).filter(|rest| !rest.is_empty()))
    }

    fn bytes(&self, address: u64, length: usize) -> Option<&'a [u8]> {
        self.rest(address)?.get(..length)
    }

    fn can_run(&self, address: u64) -> bool {
        self.parts.iter().any(|part| part.can_run && address >= part.address && address - part.address < part.data.len() as u64)
    }

    fn name(&self, address: u64) -> String {
        self.names.get(&address).cloned().unwrap_or_else(|| format!("sub_{address:x}"))
    }

    /// A text at this address, if there is one.
    fn text(&self, address: u64) -> Option<String> {
        let rest = self.rest(address)?;
        let is_letter = |byte: u8| (32..127).contains(&byte) || byte == b'\n' || byte == b'\t' || byte == b'\r';
        let narrow: String = rest.iter().take(200).take_while(|byte| is_letter(**byte)).map(|byte| char::from(*byte)).collect();
        let wide: String = rest.as_chunks::<2>().0.iter().take(200).take_while(|pair| pair[1] == 0 && is_letter(pair[0])).map(|pair| char::from(pair[0])).collect();
        let (text, ends) = if wide.len() > narrow.len() { let ends = rest.get(wide.len() * 2..wide.len() * 2 + 2) == Some(&[0, 0]); (wide, ends) } else { let ends = rest.get(narrow.len()) == Some(&0); (narrow, ends) };
        // Some languages keep their texts without an end.
        (text.len() >= if ends { 3 } else { 12 }).then(|| format!("\"{}\"", text.replace('\n', "\\n").replace('\r', "\\r").replace('\t', "\\t")))
    }
}

struct Piece {
    start: u64,
    steps: Vec<Instruction>,
    next: Vec<(Way, u64)>,
}

#[derive(Default)]
struct Body {
    pieces: BTreeMap<u64, Piece>,
    calls: BTreeSet<u64>,
    uses: BTreeSet<String>,
    end: u64,
    steps: usize,
    is_cut: bool,
}

/// The table behind `jmp [table + number * 4]`, as the usual compilers write it.
fn cases(image: &Image, before: &[Instruction], jump: &Instruction) -> Vec<u64> {
    let mut found = Vec::new();
    let mut read = |table: u64, step: u64, target: &dyn Fn(u64) -> u64| {
        for place in 0..1024 {
            let Some(entry) = image.bytes(table.wrapping_add(place * step), step as usize) else { break };
            let value = if step == 8 { u64::from_le_bytes(entry.try_into().unwrap_or_default()) } else { u32::from_le_bytes(entry.try_into().unwrap_or_default()).into() };
            let target = target(value);
            if !image.can_run(target) {
                break;
            }
            found.push(target);
        }
    };
    if jump.op0_kind() == OpKind::Memory {
        if jump.memory_index() != Register::None && jump.memory_displacement64() != 0 && matches!(jump.memory_index_scale(), 4 | 8) {
            read(jump.memory_displacement64(), jump.memory_index_scale().into(), &|value| value);
        }
    } else {
        // The number is read from a table and added to the start of the program or of the table.
        let near = &before[before.len().saturating_sub(12)..];
        let load = near.iter().rev().find(|step| matches!(step.mnemonic(), Mnemonic::Mov | Mnemonic::Movsxd) && step.op1_kind() == OpKind::Memory && step.memory_index_scale() == 4 && step.memory_index() != Register::None);
        if let Some(load) = load {
            let distance = load.memory_displacement64();
            if distance != 0 {
                read(image.base.wrapping_add(distance), 4, &|value| image.base.wrapping_add(value));
            } else if let Some(table) = near.iter().rev().find(|step| step.mnemonic() == Mnemonic::Lea && step.is_ip_rel_memory_operand() && step.op0_register() == load.memory_base()) {
                let table = table.ip_rel_memory_address();
                read(table, 4, &|value| table.wrapping_add(i64::from(value as u32 as i32) as u64));
            }
        }
    }
    found.dedup();
    found
}

/// Follows a function from its start along every way through it.
fn follow(image: &Image, start: u64, end: Option<u64>, starts: &dyn Fn(u64) -> bool) -> Body {
    let mut body = Body { end: start, ..Body::default() };
    let mut waiting = VecDeque::from([start]);
    // Where every known instruction begins, and which piece it is in.
    let mut known: BTreeMap<u64, u64> = BTreeMap::new();
    // Where functions end is only known for some. Elsewhere a jump to another function leaves this one.
    let is_inside = |target: u64| target == start || match end { Some(end) => (start..end).contains(&target), None => image.can_run(target) && !starts(target) && target.abs_diff(start) < 1 << 20 };
    while let Some(address) = waiting.pop_front() {
        if body.pieces.contains_key(&address) {
            continue;
        }
        // It leads into the middle of a piece, which becomes two.
        if let Some(owner) = known.get(&address).copied()
            && let Some(piece) = body.pieces.get_mut(&owner)
            && let Some(at) = piece.steps.iter().position(|step| step.ip() == address)
        {
            let steps = piece.steps.split_off(at);
            let next = std::mem::replace(&mut piece.next, vec![(Way::Always, address)]);
            steps.iter().for_each(|step| { known.insert(step.ip(), address); });
            body.pieces.insert(address, Piece { start: address, steps, next });
            continue;
        }
        let Some(rest) = image.rest(address).filter(|_| image.can_run(address)) else { continue };
        let mut decoder = Decoder::with_ip(if image.is_64 { 64 } else { 32 }, &rest[..rest.len().min(1 << 20)], address, DecoderOptions::NONE);
        let mut piece = Piece { start: address, steps: Vec::new(), next: Vec::new() };
        while decoder.can_decode() {
            let at = decoder.ip();
            if at != address && (known.contains_key(&at) || waiting.contains(&at)) {
                piece.next.push((Way::Always, at));
                break;
            }
            let step = decoder.decode();
            if step.is_invalid() {
                break;
            }
            known.insert(at, address);
            body.steps += 1;
            body.end = body.end.max(step.next_ip());
            piece.steps.push(step);
            let target = step.near_branch_target();
            let imported = |step: &Instruction| (step.op0_kind() == OpKind::Memory).then(|| if step.is_ip_rel_memory_operand() { step.ip_rel_memory_address() } else { step.memory_displacement64() }).and_then(|place| image.imports.get(&place));
            let mut is_over = true;
            match step.flow_control() {
                FlowControl::Next | FlowControl::Interrupt | FlowControl::XbeginXabortXend => is_over = step.mnemonic() == Mnemonic::Int3 || (step.mnemonic() == Mnemonic::Int && step.immediate8() == 0x29),
                FlowControl::Call => {
                    if image.can_run(target) && target != step.next_ip() {
                        body.calls.insert(target);
                    }
                    is_over = false;
                }
                FlowControl::IndirectCall => {
                    body.uses.extend(imported(&step).cloned());
                    is_over = false;
                }
                FlowControl::ConditionalBranch => {
                    for (way, target) in [(Way::Yes, target), (Way::No, step.next_ip())] {
                        if is_inside(target) || way == Way::No {
                            piece.next.push((way, target));
                            waiting.push_back(target);
                        } else if image.can_run(target) {
                            body.calls.insert(target);
                        }
                    }
                }
                FlowControl::UnconditionalBranch => {
                    if is_inside(target) {
                        piece.next.push((Way::Always, target));
                        waiting.push_back(target);
                    } else if image.can_run(target) {
                        body.calls.insert(target);
                    }
                }
                FlowControl::IndirectBranch => {
                    if let Some(name) = imported(&step) {
                        body.uses.insert(name.clone());
                    } else {
                        for target in cases(image, &piece.steps, &step).into_iter().filter(|target| is_inside(*target)) {
                            if !piece.next.contains(&(Way::Case, target)) {
                                piece.next.push((Way::Case, target));
                                waiting.push_back(target);
                            }
                        }
                    }
                }
                FlowControl::Return | FlowControl::Exception => {}
            }
            if is_over {
                break;
            }
            if body.steps >= MOST_STEPS {
                body.is_cut = true;
                break;
            }
        }
        if !piece.steps.is_empty() {
            piece.steps.shrink_to_fit();
            body.pieces.insert(address, piece);
        }
        if body.is_cut {
            break;
        }
    }
    let there: HashSet<u64> = body.pieces.keys().copied().collect();
    body.pieces.values_mut().for_each(|piece| piece.next.retain(|(_, target)| there.contains(target)));
    body
}

/// Functions that nothing names begin like this, right behind the end of another one.
fn beginnings(image: &Image, known: &[(u64, u64)]) -> Vec<u64> {
    let mut found = Vec::new();
    for part in image.parts.iter().filter(|part| part.can_run) {
        let mut next = known.partition_point(|(_, end)| *end <= part.address);
        let mut at = 1;
        while at + 8 < part.data.len() {
            let address = part.address + at as u64;
            while known.get(next).is_some_and(|(_, end)| *end <= address) {
                next += 1;
            }
            if let Some((start, end)) = known.get(next) && address >= *start {
                at += (end - address) as usize;
                continue;
            }
            let (before, here) = (part.data[at - 1], &part.data[at..]);
            let is_start = if image.is_64 { here.starts_with(&[0x48, 0x83, 0xec]) || here.starts_with(&[0x48, 0x89, 0x5c, 0x24]) || here.starts_with(&[0x40, 0x53, 0x48]) || here.starts_with(&[0x55, 0x48]) } else { here.starts_with(&[0x55, 0x8b, 0xec]) || here.starts_with(&[0x8b, 0xff, 0x55, 0x8b, 0xec]) || here.starts_with(&[0x55, 0x89, 0xe5]) };
            if is_start && matches!(before, 0xcc | 0xc3 | 0x90 | 0x00) {
                found.push(address);
                at += 3;
            } else {
                at += 1;
            }
        }
    }
    found
}

/// Every function that can be found, with what is in it. If there are too many, as many as there is room for.
fn all(image: &Image) -> (BTreeMap<u64, Body>, bool) {
    up_to(image, MOST_FUNCTIONS, MOST_STEPS_IN_ALL)
}

fn up_to(image: &Image, most: usize, most_steps: usize) -> (BTreeMap<u64, Body>, bool) {
    let mut bodies: BTreeMap<u64, Body> = BTreeMap::new();
    let mut waiting: BTreeMap<u64, Option<u64>> = image.seeds.clone();
    let mut has_scanned = false;
    let mut is_whole = true;
    let mut steps = 0;
    loop {
        while !waiting.is_empty() {
            let room = most.saturating_sub(bodies.len());
            if waiting.len() > room {
                is_whole = false;
                // The ones with a name say the most.
                let (mut kept, others): (BTreeMap<_, _>, BTreeMap<_, _>) = waiting.into_iter().partition(|(start, _)| image.names.contains_key(start));
                let left = room.saturating_sub(kept.len());
                kept.extend(others.into_iter().take(left));
                while kept.len() > room {
                    kept.pop_last();
                }
                waiting = kept;
            }
            let mut found: Vec<(u64, Body)> = Vec::with_capacity(waiting.len());
            let starts: Vec<(u64, Option<u64>)> = waiting.iter().map(|(start, end)| (*start, *end)).collect();
            for some in starts.chunks(AT_ONCE) {
                if steps >= most_steps {
                    is_whole = false;
                    break;
                }
                found.par_extend(some.par_iter().map(|(start, end)| (*start, follow(image, *start, *end, &|target| bodies.contains_key(&target) || waiting.contains_key(&target)))));
                steps += found[found.len() - some.len()..].iter().map(|(_, body)| body.steps).sum::<usize>();
            }
            waiting = BTreeMap::new();
            for (start, body) in found {
                is_whole &= !body.is_cut;
                for target in &body.calls {
                    waiting.entry(*target).or_insert_with(|| image.seeds.get(target).copied().flatten());
                }
                if !body.pieces.is_empty() {
                    bodies.insert(start, body);
                }
            }
            waiting.retain(|start, _| !bodies.contains_key(start) && !is_within(&bodies, *start));
            if steps >= most_steps && !waiting.is_empty() {
                is_whole = false;
                break;
            }
        }
        if has_scanned || !is_whole {
            break;
        }
        has_scanned = true;
        let known: Vec<(u64, u64)> = together(bodies.values().flat_map(|body| body.pieces.values()).filter_map(|piece| Some((piece.start, piece.steps.last()?.next_ip()))).collect());
        waiting = beginnings(image, &known).into_iter().map(|start| (start, None)).collect();
    }
    (bodies, is_whole)
}

/// Whether an address is in the middle of a function that is already there.
fn is_within(bodies: &BTreeMap<u64, Body>, address: u64) -> bool {
    bodies.range(..address).next_back().is_some_and(|(_, body)| address < body.end && body.pieces.range(..=address).next_back().is_some_and(|(_, piece)| piece.start < address && piece.steps.iter().any(|step| step.ip() == address)))
}

/// Ranges in order, and the ones that touch as one.
fn together(mut ranges: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    ranges.sort_unstable();
    let mut found: Vec<(u64, u64)> = Vec::new();
    for (start, end) in ranges {
        match found.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => found.push((start, end)),
        }
    }
    found
}

fn about(image: &Image, start: u64, body: &Body, callers: u32) -> Function {
    let ways: usize = body.pieces.values().map(|piece| piece.next.len()).sum();
    // A function that only leads on to one of another library is that one.
    let is_door = body.steps == 1 && body.uses.len() == 1 && !image.names.contains_key(&start);
    Function {
        name: if is_door { body.uses.first().cloned().unwrap_or_default() } else { image.name(start) },
        address: start,
        size: body.pieces.values().map(|piece| piece.steps.last().map_or(0, |last| last.next_ip() - piece.start)).sum(),
        blocks: body.pieces.len() as u32,
        steps: body.steps as u32,
        ways: (ways + 2).saturating_sub(body.pieces.len()) as u32,
        callers,
        uses: body.uses.iter().take(200).cloned().collect(),
    }
}

/// How many functions call each one.
fn called(bodies: &BTreeMap<u64, Body>) -> HashMap<u64, u32> {
    let mut callers: HashMap<u64, u32> = HashMap::new();
    for (start, body) in bodies {
        body.calls.iter().filter(|target| *target != start).for_each(|target| *callers.entry(*target).or_default() += 1);
    }
    callers
}

const CUT: &str = "Some of its functions: there are too many, or they are endless";

/// Something with methods, if it is that.
fn with_managed<T>(bytes: &[u8], job: impl FnOnce(&dyn Managed) -> T) -> Option<T> {
    if let Some(file) = Assembly::read(bytes).filter(|file| !file.methods().is_empty()) {
        return Some(job(&file));
    }
    Class::read(bytes).map(|file| job(&file))
}

/// Every function with its print, to compare it.
fn printed(bytes: &[u8]) -> (Vec<(Function, Print)>, Vec<String>) {
    if let Some(functions) = with_managed(bytes, managed::functions) {
        return (functions, vec![]);
    }
    let image = match Image::new(bytes) {
        Ok(image) => image,
        Err(why) => return (vec![], vec![why]),
    };
    let (bodies, is_whole) = all(&image);
    let callers = called(&bodies);
    let functions = bodies.par_iter().map(|(start, body)| (about(&image, *start, body, callers.get(start).copied().unwrap_or(0)), print(body))).collect();
    (functions, gaps(is_whole))
}

fn gaps(is_whole: bool) -> Vec<String> {
    if is_whole { vec![] } else { vec![CUT.to_owned()] }
}

pub fn functions(bytes: &[u8]) -> Code {
    if let Some((functions, outline)) = with_managed(bytes, managed::outlined) {
        return Code { functions, outline, gaps: vec![] };
    }
    let image = match Image::new(bytes) {
        Ok(image) => image,
        Err(why) => return Code { gaps: vec![why], ..Code::default() },
    };
    let (bodies, is_whole) = all(&image);
    let callers = called(&bodies);
    let functions: Vec<Function> = bodies.par_iter().map(|(start, body)| about(&image, *start, body, callers.get(start).copied().unwrap_or(0))).collect();
    let outline = outline(bodies.values().map(|body| (body.pieces.values().map(|piece| (piece.start, piece.steps.len(), &*piece.next)).collect(), body.calls.iter().copied())), &functions);
    Code { functions, outline, gaps: gaps(is_whole) }
}

pub fn outline<'p>(all: impl Iterator<Item = (Vec<(u64, usize, &'p [(Way, u64)])>, impl Iterator<Item = u64>)>, functions: &[Function]) -> Outline {
    let mut outline = Outline::default();
    for (pieces, calls) in all {
        outline.add(&pieces, calls.filter_map(|target| functions.binary_search_by_key(&target, |function| function.address).ok()).map(|place| place as u32));
    }
    outline
}

/// Keeps the text of an instruction.
struct Words(String);

impl FormatterOutput for Words {
    fn write(&mut self, text: &str, _: FormatterTextKind) {
        self.0.push_str(text);
    }
}

fn step(image: &Image, formatter: &mut IntelFormatter, instruction: &Instruction) -> Loose {
    let mut words = Words(String::new());
    formatter.format(instruction, &mut words);
    let branch = instruction.near_branch_target();
    let has_memory = (0..instruction.op_count()).any(|place| instruction.op_kind(place) == OpKind::Memory);
    let place = if has_memory && instruction.is_ip_rel_memory_operand() { Some(instruction.ip_rel_memory_address()) } else if has_memory && instruction.memory_base() == Register::None { Some(instruction.memory_displacement64()) } else { None };
    let number = (0..instruction.op_count()).filter(|place| matches!(instruction.op_kind(*place), OpKind::Immediate32 | OpKind::Immediate64 | OpKind::Immediate32to64)).map(|place| instruction.immediate(place)).next();
    let bytes = image.bytes(instruction.ip(), instruction.len()).unwrap_or_default();
    Loose {
        step: Step { address: instruction.ip(), bytes: crate::hex(bytes), text: words.0, note: None, target: None },
        branch: (branch != 0 && image.can_run(branch)).then_some(branch),
        places: place.into_iter().chain(number).filter(|address| *address > 0xffff).map(|address| match image.imports.get(&address) { Some(name) => (address, Some(name.clone()), true), None => (address, image.text(address), false) }).collect(),
    }
}

/// The instructions of some pieces, one list for each. Their starts are known from the outline.
pub fn part(bytes: &[u8], wanted: &[Wanted]) -> Result<Vec<Vec<Loose>>, String> {
    if let Some(found) = with_managed(bytes, |file| managed::part(file, wanted)) {
        return Ok(found);
    }
    let image = Image::new(bytes)?;
    let mut formatter = IntelFormatter::new();
    formatter.options_mut().set_hex_prefix("0x");
    formatter.options_mut().set_hex_suffix("");
    formatter.options_mut().set_uppercase_hex(false);
    formatter.options_mut().set_space_after_operand_separator(true);
    formatter.options_mut().set_branch_leading_zeros(false);
    formatter.options_mut().set_rip_relative_addresses(false);
    Ok(wanted.iter().map(|wanted| {
        let Some(rest) = image.rest(wanted.start).filter(|_| image.can_run(wanted.start)) else { return vec![] };
        let decoder = Decoder::with_ip(if image.is_64 { 64 } else { 32 }, &rest[..rest.len().min(1 << 20)], wanted.start, DecoderOptions::NONE);
        decoder.into_iter().take_while(|step| !step.is_invalid()).skip(wanted.skip as usize).take(wanted.count as usize).map(|instruction| step(&image, &mut formatter, &instruction)).collect()
    }).collect())
}

fn mix(mut value: u64) -> u64 {
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^= value >> 33;
    value = value.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    value ^ value >> 33
}

/// What a function does, without its addresses and without which register was free.
fn print(body: &Body) -> Print {
    let mut info = InstructionInfoFactory::new();
    let mut words: Vec<u64> = Vec::with_capacity(body.steps);
    for instruction in body.pieces.values().flat_map(|piece| &piece.steps) {
        let mut word = instruction.mnemonic() as u64;
        for place in 0..instruction.op_count().min(3) {
            let kind = match instruction.op_kind(place) {
                OpKind::Register => 1 + instruction.op_register(place).size() as u64,
                OpKind::Memory => 100,
                OpKind::NearBranch16 | OpKind::NearBranch32 | OpKind::NearBranch64 => 101,
                // Small numbers mean something. Large ones are often addresses.
                _ => instruction.try_immediate(place).ok().filter(|number| *number < 0x10000).map_or(102, |number| 200 + number),
            };
            word = mix(word.wrapping_mul(31).wrapping_add(kind));
        }
        if info.info(instruction).op0_access() == OpAccess::Write {
            word ^= 0x5555;
        }
        words.push(word);
    }
    print_of(&words, body.uses.iter().map(String::as_str))
}

pub fn print_of<'n>(words: &[u64], uses: impl Iterator<Item = &'n str>) -> Print {
    let mut lowest = [u32::MAX; PRINTS];
    let mut add = |value: u64| for (place, low) in lowest.iter_mut().enumerate() {
        *low = (*low).min((mix(value ^ (place as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)) >> 32) as u32);
    };
    words.windows(3).for_each(|three| add(mix(three[0]) ^ mix(three[1]).rotate_left(17) ^ mix(three[2]).rotate_left(41)));
    uses.for_each(|name| add(name.bytes().fold(7, |sum, byte| mix(sum ^ u64::from(byte)))));
    lowest
}

/// Which functions of two programs do nearly the same. Tiny ones are alike everywhere and say nothing.
pub fn alike(one: &[u8], other: &[u8]) -> Alike {
    const LEAST: u32 = 12;
    let ((ones, first), (others, second)) = rayon::join(|| printed(one), || printed(other));
    let mut found = Alike { gaps: first.into_iter().chain(second).collect(), ..Alike::default() };
    found.gaps.dedup();
    let long = |all: Vec<(Function, Print)>| -> Vec<(Function, Print)> { all.into_iter().filter(|(own, _)| own.steps >= LEAST).collect() };
    let (ones, others) = (long(ones), long(others));
    // Functions that share three numbers in the same places are worth a closer look.
    let mut shelves: HashMap<(usize, [u32; 3]), Vec<usize>> = HashMap::new();
    for (index, (_, print)) in others.iter().enumerate() {
        for (shelf, numbers) in print.as_chunks::<3>().0.iter().enumerate() {
            let shelf = shelves.entry((shelf, *numbers)).or_default();
            if shelf.len() < 200 {
                shelf.push(index);
            }
        }
    }
    let mut candidates: Vec<(u8, usize, usize)> = ones.par_iter().enumerate().flat_map_iter(|(index, (_, print))| {
        let near: HashSet<usize> = print.as_chunks::<3>().0.iter().enumerate().filter_map(|(shelf, numbers)| shelves.get(&(shelf, *numbers))).flatten().copied().collect();
        near.into_iter().map(|place| {
            let same = print.iter().zip(&others[place].1).filter(|(a, b)| a == b).count();
            ((same * 100 / PRINTS) as u8, index, place)
        }).filter(|(alike, ..)| *alike >= 50).collect::<Vec<_>>()
    }).collect();
    // The best pairs come first, and every function is only in one of them.
    candidates.sort_unstable_by_key(|(alike, one, other)| (std::cmp::Reverse(*alike), ones[*one].0.steps.abs_diff(others[*other].0.steps), *one, *other));
    let (mut taken_one, mut taken_other) = (HashSet::new(), HashSet::new());
    let mut shared = 0;
    for (alike, index, place) in candidates {
        if taken_one.contains(&index) || taken_other.contains(&place) {
            continue;
        }
        taken_one.insert(index);
        taken_other.insert(place);
        let (first, second) = (&ones[index].0, &others[place].0);
        shared += u64::from(first.steps + second.steps) * u64::from(alike) / 100;
        found.pairs.push(Pair { one: first.clone(), other: second.clone(), alike });
    }
    let whole: u64 = ones.iter().chain(&others).map(|(own, _)| u64::from(own.steps)).sum();
    found.share = (shared * 100).checked_div(whole).unwrap_or(0) as u8;
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_with_too_many_functions_shows_as_many_as_fit() {
        let bytes = std::fs::read(r"C:\Windows\System32\curl.exe").unwrap();
        let image = Image::new(&bytes).unwrap();
        let (whole, is_whole) = all(&image);
        assert!(is_whole && whole.len() > 1000);
        for (most, most_steps) in [(500, usize::MAX), (usize::MAX, 20_000)] {
            let (some, is_whole) = up_to(&image, most, most_steps);
            assert!(!is_whole && some.len() > 100 && some.len() < whole.len() && some.len() <= most, "{}", some.len());
            assert!(image.names.iter().filter(|(_, name)| *name == "entry").all(|(start, _)| most_steps != usize::MAX || some.contains_key(start)));
        }
    }
}
