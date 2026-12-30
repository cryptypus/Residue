//! What .NET and Java have in common: methods made of simple steps, which name what they use.

use std::{borrow::Cow, collections::{BTreeSet, HashMap}};

use crate::code::{self, Function, Loose, Outline, Print, Step, Wanted, Way, print_of};

pub enum Flow {
    Next,
    End,
    Jump(u64),
    Branch(u64),
    /// Many ways, and whether it can also go on.
    Cases(Vec<u64>, bool),
}

pub enum Callee {
    /// A method of this file, by its address.
    Own(u64),
    Other(String),
}

pub struct Op {
    pub address: u64,
    pub size: usize,
    pub text: Cow<'static, str>,
    pub note: Option<String>,
    pub callee: Option<Callee>,
    pub flow: Flow,
    /// What it is, without places and names.
    pub word: u64,
}

pub struct Method {
    pub name: String,
    pub address: u64,
}

/// A file with methods. Texts are only made when somebody reads them.
pub trait Managed: Sync {
    fn methods(&self) -> &[Method];
    fn ops(&self, method: usize, with_text: bool) -> Vec<Op>;
    fn bytes(&self) -> &[u8];
}

/// Steps cut into pieces that run from their start to their end.
fn blocks(ops: &[Op]) -> Vec<(usize, usize, Vec<(Way, u64)>)> {
    let places: HashMap<u64, usize> = ops.iter().enumerate().map(|(index, op)| (op.address, index)).collect();
    let mut starts = BTreeSet::from([0]);
    for (index, op) in ops.iter().enumerate() {
        let targets: &[u64] = match &op.flow {
            Flow::Next => continue,
            Flow::End => &[],
            Flow::Jump(target) | Flow::Branch(target) => std::slice::from_ref(target),
            Flow::Cases(targets, _) => targets,
        };
        starts.extend(targets.iter().filter_map(|target| places.get(target)));
        starts.insert(index + 1);
    }
    let starts: Vec<usize> = starts.into_iter().filter(|start| *start < ops.len()).collect();
    starts.iter().enumerate().map(|(index, start)| {
        let end = starts.get(index + 1).copied().unwrap_or(ops.len());
        let after = ops.get(end).map(|op| op.address);
        let mut next: Vec<(Way, u64)> = match &ops[end - 1].flow {
            Flow::Next => after.map(|after| (Way::Always, after)).into_iter().collect(),
            Flow::End => vec![],
            Flow::Jump(target) => vec![(Way::Always, *target)],
            Flow::Branch(target) => [(Way::Yes, Some(*target)), (Way::No, after)].into_iter().filter_map(|(way, target)| Some((way, target?))).collect(),
            Flow::Cases(targets, goes_on) => {
                let mut all: Vec<u64> = targets.clone();
                all.sort_unstable();
                all.dedup();
                all.into_iter().map(|target| (Way::Case, target)).chain(after.filter(|_| *goes_on).map(|after| (Way::No, after))).collect()
            }
        };
        next.retain(|(_, target)| places.contains_key(target));
        (*start, end, next)
    }).collect()
}

fn about(method: &Method, ops: &[Op], callers: u32) -> Function {
    let blocks = blocks(ops);
    let ways: usize = blocks.iter().map(|(.., next)| next.len()).sum();
    let uses: BTreeSet<&str> = ops.iter().filter_map(|op| if let Some(Callee::Other(name)) = &op.callee { Some(name.as_str()) } else { None }).collect();
    Function {
        name: method.name.clone(),
        address: method.address,
        size: ops.iter().map(|op| op.size as u64).sum(),
        blocks: blocks.len() as u32,
        steps: ops.len() as u32,
        ways: (ways + 2).saturating_sub(blocks.len()) as u32,
        callers,
        uses: uses.into_iter().take(200).map(str::to_owned).collect(),
    }
}

fn own_calls(ops: &[Op]) -> BTreeSet<u64> {
    ops.iter().filter_map(|op| if let Some(Callee::Own(target)) = op.callee { Some(target) } else { None }).collect()
}

pub fn functions(file: &dyn Managed) -> Vec<(Function, Print)> {
    use rayon::prelude::*;
    let found: Vec<(Function, Print, BTreeSet<u64>)> = file.methods().par_iter().enumerate().map(|(index, method)| {
        let ops = file.ops(index, false);
        let words: Vec<u64> = ops.iter().map(|op| op.word).collect();
        let own = about(method, &ops, 0);
        let print = print_of(&words, own.uses.iter().map(String::as_str));
        (own, print, own_calls(&ops))
    }).collect();
    let mut callers: HashMap<u64, u32> = HashMap::new();
    for (own, _, calls) in &found {
        calls.iter().filter(|target| **target != own.address).for_each(|target| *callers.entry(*target).or_default() += 1);
    }
    found.into_iter().map(|(own, print, _)| (Function { callers: callers.get(&own.address).copied().unwrap_or(0), ..own }, print)).collect()
}

/// By their addresses, and how they lie.
pub fn outlined(file: &dyn Managed) -> (Vec<Function>, Outline) {
    use rayon::prelude::*;
    let mut functions: Vec<(usize, Function)> = functions(file).into_iter().map(|(function, _)| function).enumerate().collect();
    functions.sort_by_key(|(_, function)| function.address);
    let (order, functions): (Vec<usize>, Vec<Function>) = functions.into_iter().unzip();
    let made: Vec<(Vec<_>, BTreeSet<u64>)> = order.par_iter().map(|index| {
        let ops = file.ops(*index, false);
        (blocks(&ops).into_iter().map(|(from, to, next)| (ops[from].address, to - from, next)).collect(), own_calls(&ops))
    }).collect();
    let outline = code::outline(made.iter().map(|(pieces, calls): &(Vec<(u64, usize, Vec<(Way, u64)>)>, _)| (pieces.iter().map(|(start, steps, next)| (*start, *steps, &**next)).collect(), calls.iter().copied())), &functions);
    (functions, outline)
}

/// The steps of some pieces, one list for each.
pub fn part(file: &dyn Managed, wanted: &[Wanted]) -> Vec<Vec<Loose>> {
    let methods = file.methods();
    let mut order: Vec<usize> = (0..methods.len()).collect();
    order.sort_by_key(|index| methods[*index].address);
    let is_known = |address: u64| order.binary_search_by_key(&address, |index| methods[*index].address).is_ok();
    let bytes = file.bytes();
    let step = |op: &Op| Loose::from(Step {
        address: op.address,
        bytes: usize::try_from(op.address).ok().and_then(|at| bytes.get(at..at.checked_add(op.size.min(32))?)).map(crate::hex).unwrap_or_default(),
        text: op.text.to_string(),
        note: op.note.clone(),
        target: match (&op.callee, &op.flow) { (Some(Callee::Own(target)), _) => Some(*target).filter(|target| is_known(*target)), (_, Flow::Jump(target) | Flow::Branch(target)) => Some(*target), _ => None },
    });
    // Pieces of the same method mostly come one after the other.
    let mut last: Option<(usize, Vec<Op>)> = None;
    wanted.iter().map(|wanted| {
        let Some(index) = order[..order.partition_point(|index| methods[*index].address <= wanted.start)].last().copied() else { return vec![] };
        if last.as_ref().is_none_or(|(known, _)| *known != index) {
            last = Some((index, file.ops(index, true)));
        }
        let ops = last.as_ref().map_or(&[][..], |(_, ops)| ops);
        let Some(at) = ops.iter().position(|op| op.address == wanted.start) else { return vec![] };
        ops[at..].iter().skip(wanted.skip as usize).take(wanted.count as usize).map(step).collect()
    }).collect()
}
