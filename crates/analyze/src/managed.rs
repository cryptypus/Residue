//! What .NET and Java have in common: methods made of simple steps, which name what they use.

use std::{borrow::Cow, collections::{BTreeMap, BTreeSet, HashMap}};

use crate::code::{Block, Function, Listing, Print, Step, Way, print_of};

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

pub fn listing(file: &dyn Managed, address: u64) -> Result<Listing, String> {
    use rayon::prelude::*;
    let missing = || "There is no function there".to_owned();
    let methods = file.methods();
    let mut order: Vec<usize> = (0..methods.len()).collect();
    order.sort_unstable_by_key(|index| methods[*index].address);
    let index = order[..order.partition_point(|index| methods[*index].address <= address)].last().copied().ok_or_else(missing)?;
    let ops = file.ops(index, true);
    if address != methods[index].address && !ops.iter().any(|op| op.address == address) {
        return Err(missing());
    }
    let names: BTreeMap<u64, &str> = methods.iter().map(|method| (method.address, method.name.as_str())).collect();
    let start = methods[index].address;
    let mut callers: Vec<(u64, String)> = methods.par_iter().enumerate().filter(|(_, method)| method.address != start).filter(|(index, _)| own_calls(&file.ops(*index, false)).contains(&start)).map(|(_, method)| (method.address, method.name.clone())).collect();
    let count = callers.len() as u32;
    callers.truncate(500);
    let bytes = file.bytes();
    let step = |op: &Op| Step {
        address: op.address,
        bytes: bytes.get(op.address as usize..op.address as usize + op.size.min(32)).map(crate::hex).unwrap_or_default(),
        text: op.text.to_string(),
        note: op.note.clone(),
        target: if let Some(Callee::Own(target)) = op.callee { names.contains_key(&target).then_some(target) } else { None },
    };
    Ok(Listing {
        function: about(&methods[index], &ops, count),
        blocks: blocks(&ops).into_iter().map(|(from, to, next)| Block { address: ops[from].address, steps: ops[from..to].iter().map(step).collect(), next }).collect(),
        callers,
    })
}
