//! Compiled Java classes: their methods and what they use.

use std::{borrow::Cow, collections::HashMap};

use crate::{managed::{Callee, Flow, Managed, Method, Op}, structure::Import};

enum Constant {
    Text(String),
    Number(String),
    /// A class, a text or a type: it points to its name.
    Name(u8, usize),
    /// Two others: of whom, and what.
    Pair(u8, usize, usize),
    Empty,
}

pub struct Class<'a> {
    bytes: &'a [u8],
    constants: Vec<Constant>,
    pub name: String,
    pub version: u16,
    methods: Vec<Method>,
    sizes: Vec<usize>,
    own: HashMap<(String, String), u64>,
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn part(&mut self, size: usize) -> Option<&'a [u8]> {
        let part = self.bytes.get(self.at..self.at.checked_add(size)?)?;
        self.at += size;
        Some(part)
    }
    fn number(&mut self, size: usize) -> Option<usize> {
        Some(self.part(size)?.iter().fold(0, |all, byte| all << 8 | usize::from(*byte)))
    }
}

pub fn is_class(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\xca\xfe\xba\xbe") && bytes.get(6..8).is_some_and(|version| (45..120).contains(&u16::from_be_bytes([version[0], version[1]])))
}

impl<'a> Class<'a> {
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        is_class(bytes).then_some(())?;
        let mut from = Reader { bytes, at: 6 };
        let version = from.number(2)? as u16;
        let count = from.number(2)?;
        let mut constants = vec![Constant::Empty];
        while constants.len() < count {
            let kind = from.number(1)? as u8;
            constants.push(match kind {
                1 => { let size = from.number(2)?; Constant::Text(String::from_utf8_lossy(from.part(size)?).into_owned()) }
                3 => Constant::Number((from.number(4)? as u32 as i32).to_string()),
                4 => Constant::Number(f32::from_bits(from.number(4)? as u32).to_string()),
                5 | 6 => {
                    let value = u64::from_be_bytes(*from.part(8)?.first_chunk()?);
                    Constant::Number(if kind == 5 { (value as i64).to_string() } else { f64::from_bits(value).to_string() })
                }
                7 | 8 | 16 | 19 | 20 => Constant::Name(kind, from.number(2)?),
                9..=12 | 17 | 18 => Constant::Pair(kind, from.number(2)?, from.number(2)?),
                15 => { from.part(3)?; Constant::Empty }
                _ => return None,
            });
            // These two take two places.
            if matches!(kind, 5 | 6) {
                constants.push(Constant::Empty);
            }
        }
        let mut class = Self { bytes, constants, name: String::new(), version, methods: vec![], sizes: vec![], own: HashMap::new() };
        from.part(2)?;
        class.name = class.text(from.number(2)?).replace('/', ".");
        from.part(2)?;
        let interfaces = from.number(2)?;
        from.part(interfaces * 2)?;
        for is_method in [false, true] {
            for _ in 0..from.number(2)? {
                from.part(2)?;
                let (name, kind) = (class.text(from.number(2)?), class.text(from.number(2)?));
                for _ in 0..from.number(2)? {
                    let attribute = class.text(from.number(2)?);
                    let size = from.number(4)?;
                    let start = from.at;
                    from.part(size)?;
                    if is_method && attribute == "Code" {
                        let mut code = Reader { bytes, at: start + 4 };
                        let size = code.number(4)?;
                        code.bytes.get(code.at..code.at.checked_add(size)?)?;
                        class.own.insert((name.clone(), kind.clone()), code.at as u64);
                        class.methods.push(Method { name: format!("{}::{name}", class.name), address: code.at as u64 });
                        class.sizes.push(size);
                    }
                }
            }
        }
        Some(class)
    }

    fn text(&self, index: usize) -> String {
        self.name_of(index, 0)
    }

    fn name_of(&self, index: usize, depth: usize) -> String {
        match self.constants.get(index) {
            Some(Constant::Text(text) | Constant::Number(text)) => text.clone(),
            // A damaged file can point in circles.
            _ if depth > 5 => String::new(),
            Some(Constant::Name(_, other)) => self.name_of(*other, depth + 1),
            Some(Constant::Pair(kind, one, other)) => match kind {
                12 => self.name_of(*one, depth + 1),
                17 | 18 => self.name_of(*other, depth + 1),
                _ => format!("{}::{}", self.name_of(*one, depth + 1).replace('/', "."), self.name_of(*other, depth + 1)),
            },
            _ => String::new(),
        }
    }

    /// The method of this class that is meant, if it is one.
    fn own_method(&self, index: usize) -> Option<u64> {
        let Some(Constant::Pair(10 | 11, class, what)) = self.constants.get(index) else { return None };
        let Some(Constant::Pair(12, name, kind)) = self.constants.get(*what) else { return None };
        (self.text(*class).replace('/', ".") == self.name).then(|| self.own.get(&(self.text(*name), self.text(*kind))).copied()).flatten()
    }

    pub fn uses(&self) -> Vec<Import> {
        self.constants.iter().enumerate().filter_map(|(index, constant)| {
            let Constant::Pair(10 | 11, class, _) = constant else { return None };
            let class = self.text(*class).replace('/', ".");
            (class != self.name).then(|| Import { library: class.rsplit_once('.').map(|(package, _)| package.to_owned()).unwrap_or_default(), name: self.text(index), address: 0, is_late: false })
        }).collect()
    }
}

/// b one byte, w two, c a constant (one byte), C a constant, l a local, r and R ways, and some with their own order.
const STEPS: &str = "nop aconst_null iconst_m1 iconst_0 iconst_1 iconst_2 iconst_3 iconst_4 iconst_5 lconst_0 lconst_1 fconst_0 fconst_1 fconst_2 dconst_0 dconst_1 bipush/b sipush/w ldc/c ldc_w/C ldc2_w/C iload/l lload/l fload/l dload/l aload/l iload_0 iload_1 iload_2 iload_3 lload_0 lload_1 lload_2 lload_3 fload_0 fload_1 fload_2 fload_3 dload_0 dload_1 dload_2 dload_3 aload_0 aload_1 aload_2 aload_3 iaload laload faload daload aaload baload caload saload istore/l lstore/l fstore/l dstore/l astore/l istore_0 istore_1 istore_2 istore_3 lstore_0 lstore_1 lstore_2 lstore_3 fstore_0 fstore_1 fstore_2 fstore_3 dstore_0 dstore_1 dstore_2 dstore_3 astore_0 astore_1 astore_2 astore_3 iastore lastore fastore dastore aastore bastore castore sastore pop pop2 dup dup_x1 dup_x2 dup2 dup2_x1 dup2_x2 swap iadd ladd fadd dadd isub lsub fsub dsub imul lmul fmul dmul idiv ldiv fdiv ddiv irem lrem frem drem ineg lneg fneg dneg ishl lshl ishr lshr iushr lushr iand land ior lor ixor lxor iinc/w i2l i2f i2d l2i l2f l2d f2i f2l f2d d2i d2l d2f i2b i2c i2s lcmp fcmpl fcmpg dcmpl dcmpg ifeq/r ifne/r iflt/r ifge/r ifgt/r ifle/r if_icmpeq/r if_icmpne/r if_icmplt/r if_icmpge/r if_icmpgt/r if_icmple/r if_acmpeq/r if_acmpne/r goto/r jsr/r ret/l tableswitch/t lookupswitch/u ireturn lreturn freturn dreturn areturn return getstatic/C putstatic/C getfield/C putfield/C invokevirtual/C invokespecial/C invokestatic/C invokeinterface/I invokedynamic/I new/C newarray/b anewarray/C arraylength athrow checkcast/C instanceof/C monitorenter monitorexit wide/x multianewarray/M ifnull/r ifnonnull/r goto_w/R jsr_w/R";

static NAMES: std::sync::LazyLock<Vec<(&str, u8)>> = std::sync::LazyLock::new(|| STEPS.split(' ').map(|word| word.split_once('/').map_or((word, 0), |(name, kind)| (name, kind.as_bytes()[0]))).collect());

impl Managed for Class<'_> {
    fn methods(&self) -> &[Method] {
        &self.methods
    }

    fn bytes(&self) -> &[u8] {
        self.bytes
    }

    fn ops(&self, method: usize, _: bool) -> Vec<Op> {
        let start = self.methods[method].address as usize;
        let code = &self.bytes[start..start + self.sizes[method]];
        let number = |at: usize, size: usize| code.get(at..at + size).map_or(0, |bytes| bytes.iter().fold(0usize, |all, byte| all << 8 | usize::from(*byte)));
        let far = |at: usize, step: i64| u64::try_from((start + at) as i64 + step).unwrap_or(0);
        let mut all = Vec::new();
        let mut at = 0;
        while let Some((name, kind)) = code.get(at).and_then(|first| NAMES.get(usize::from(*first))).copied() {
            let (mut note, mut callee, mut flow) = (None, None, Flow::Next);
            let mut word = u64::from(code[at]);
            let next = at + 1;
            let (length, operand) = match kind {
                0 => (0, String::new()),
                b'b' => (1, (number(next, 1) as u8 as i8).to_string()),
                b'l' => (1, number(next, 1).to_string()),
                b'w' if name == "iinc" => (2, format!("{} {}", number(next, 1), number(next + 1, 1) as u8 as i8)),
                b'w' => (2, (number(next, 2) as u16 as i16).to_string()),
                b'c' | b'C' => {
                    let size = if kind == b'c' { 1 } else { 2 };
                    let index = number(next, size);
                    let text = self.text(index);
                    if name.starts_with("invoke") {
                        callee = Some(self.own_method(index).map_or_else(|| Callee::Other(text.clone()), Callee::Own));
                    }
                    if matches!(self.constants.get(index), Some(Constant::Name(8, _))) {
                        note = Some(format!("\"{}\"", text.chars().take(1000).collect::<String>()));
                        (size, String::new())
                    } else {
                        (size, text)
                    }
                }
                b'I' => {
                    let text = self.text(number(next, 2));
                    callee = Some(Callee::Other(text.clone()));
                    (4, text)
                }
                b'M' => (3, self.text(number(next, 2))),
                b'r' | b'R' => {
                    let size = if kind == b'r' { 2 } else { 4 };
                    let target = far(at, if size == 2 { i64::from(number(next, 2) as u16 as i16) } else { i64::from(number(next, 4) as u32 as i32) });
                    flow = if name.starts_with("goto") { Flow::Jump(target) } else { Flow::Branch(target) };
                    (size, format!("0x{target:x}"))
                }
                b'x' => if code.get(next) == Some(&0x84) { (5, format!("iinc {}", number(next + 1, 2))) } else { (3, format!("{} {}", code.get(next).and_then(|first| NAMES.get(usize::from(*first))).map_or("?", |(name, _)| name), number(next + 1, 2))) },
                _ => {
                    // Lists begin at a place that can be divided by four.
                    let from = (at + 4) & !3;
                    let first = far(at, i64::from(number(from, 4) as u32 as i32));
                    let (list, count, step) = if kind == b't' { (from + 12, (number(from + 8, 4) as u32 as i32).saturating_sub(number(from + 4, 4) as u32 as i32).saturating_add(1).max(0) as usize, 4) } else { (from + 8, number(from + 4, 4), 8) };
                    let count = count.min(code.len() / step);
                    flow = Flow::Cases((0..count).map(|index| far(at, i64::from(number(list + index * step + step - 4, 4) as u32 as i32))).chain([first]).collect(), false);
                    (list + count * step - next, format!("{count} ways"))
                }
            };
            if name.ends_with("return") || matches!(name, "athrow" | "ret") {
                flow = Flow::End;
            }
            if matches!(kind, b'b' | b'l') {
                word = word << 16 | number(next, 1) as u64;
            }
            let size = 1 + length;
            if at + size > code.len() {
                break;
            }
            all.push(Op { address: (start + at) as u64, size, text: if operand.is_empty() { Cow::Borrowed(name) } else { Cow::Owned(format!("{name} {operand}")) }, note, callee, flow, word });
            at += size;
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_has_its_number() {
        for (name, number) in [("bipush", 0x10), ("aload_0", 0x2a), ("istore", 0x36), ("pop", 0x57), ("iadd", 0x60), ("iinc", 0x84), ("ifeq", 0x99), ("goto", 0xa7), ("return", 0xb1), ("invokevirtual", 0xb6), ("new", 0xbb), ("athrow", 0xbf), ("wide", 0xc4), ("jsr_w", 0xc9)] {
            assert_eq!(NAMES.iter().position(|(own, _)| *own == name), Some(number), "{name}");
        }
    }
}
