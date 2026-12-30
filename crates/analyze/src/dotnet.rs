//! .NET programs: their methods, what they use from other libraries, and the files in them.

use std::{borrow::Cow, collections::HashMap, io::Read};

use object::{LittleEndian as LE, pe, read::pe::{ImageNtHeaders, PeFile, PeFile32, PeFile64, SectionTable}};

use crate::{managed::{Callee, Flow, Managed, Method, Op}, structure::Import};

#[derive(Clone, Copy)]
enum Column {
    Two,
    Four,
    Text,
    Guid,
    Blob,
    Row(usize),
    /// One of several tables: how many bits say which one.
    Any(u32, &'static [usize]),
}

use Column::{Any, Blob, Four, Guid, Row, Text, Two};

const NONE: usize = 63;
const TYPE: Column = Any(2, &[0x02, 0x01, 0x1b]);
const CONSTANT: Column = Any(2, &[0x04, 0x08, 0x17]);
const ATTRIBUTE: Column = Any(5, &[0x06, 0x04, 0x01, 0x02, 0x08, 0x09, 0x0a, 0x00, 0x0e, 0x17, 0x14, 0x11, 0x1a, 0x1b, 0x20, 0x23, 0x26, 0x27, 0x28, 0x2a, 0x2c, 0x2b]);
const PARENT: Column = Any(3, &[0x02, 0x01, 0x1a, 0x06, 0x1b]);
const METHOD: Column = Any(1, &[0x06, 0x0a]);
const PLACE: Column = Any(2, &[0x26, 0x23, 0x27]);

/// The tables of every .NET file, as its standard describes them.
const TABLES: [&[Column]; 45] = [
    &[Two, Text, Guid, Guid, Guid],
    &[Any(2, &[0x00, 0x1a, 0x23, 0x01]), Text, Text],
    &[Four, Text, Text, TYPE, Row(0x04), Row(0x06)],
    &[Row(0x04)],
    &[Two, Text, Blob],
    &[Row(0x06)],
    &[Four, Two, Two, Text, Blob, Row(0x08)],
    &[Row(0x08)],
    &[Two, Two, Text],
    &[Row(0x02), TYPE],
    &[PARENT, Text, Blob],
    &[Two, CONSTANT, Blob],
    &[ATTRIBUTE, Any(3, &[NONE, NONE, 0x06, 0x0a, NONE]), Blob],
    &[Any(1, &[0x04, 0x08]), Blob],
    &[Two, Any(2, &[0x02, 0x06, 0x20]), Blob],
    &[Two, Four, Row(0x02)],
    &[Four, Row(0x04)],
    &[Blob],
    &[Row(0x02), Row(0x14)],
    &[Row(0x14)],
    &[Two, Text, TYPE],
    &[Row(0x02), Row(0x17)],
    &[Row(0x17)],
    &[Two, Text, Blob],
    &[Two, Row(0x06), Any(1, &[0x14, 0x17])],
    &[Row(0x02), METHOD, METHOD],
    &[Text],
    &[Blob],
    &[Two, Any(1, &[0x04, 0x06]), Text, Row(0x1a)],
    &[Four, Row(0x04)],
    &[Four, Four],
    &[Four],
    &[Four, Two, Two, Two, Two, Four, Blob, Text, Text],
    &[Four],
    &[Four, Four, Four],
    &[Two, Two, Two, Two, Four, Blob, Text, Text, Blob],
    &[Four, Row(0x23)],
    &[Four, Four, Four, Row(0x23)],
    &[Four, Text, Blob],
    &[Four, Four, Text, Text, PLACE],
    &[Four, Four, Text, PLACE],
    &[Row(0x02), Row(0x02)],
    &[Two, Two, Any(1, &[0x02, 0x06]), Text],
    &[METHOD, Blob],
    &[Row(0x2a), TYPE],
];

struct Table {
    rows: usize,
    size: usize,
    place: usize,
    /// Where each column begins, and whether it takes four bytes.
    columns: Vec<(usize, bool)>,
}

pub struct Assembly<'a> {
    bytes: &'a [u8],
    /// Where addresses of the running program are in the file.
    sections: Vec<(u32, u32, usize)>,
    tables: Vec<Table>,
    list: &'a [u8],
    strings: &'a [u8],
    users: &'a [u8],
    resources: u32,
    methods: Vec<Method>,
    /// The row of each method, and the address of each row.
    rows: Vec<usize>,
    addresses: HashMap<usize, u64>,
}

fn two(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?).into())
}

fn four(bytes: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?) as usize)
}

/// Lengths in front of texts take one, two or four bytes.
fn length(bytes: &[u8]) -> Option<(usize, usize)> {
    let first = usize::from(*bytes.first()?);
    Some(match first {
        0..0x80 => (first, 1),
        0x80..0xc0 => ((first & 0x3f) << 8 | usize::from(*bytes.get(1)?), 2),
        _ => ((first & 0x1f) << 24 | usize::from(*bytes.get(1)?) << 16 | usize::from(*bytes.get(2)?) << 8 | usize::from(*bytes.get(3)?), 4),
    })
}

impl<'a> Assembly<'a> {
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let of = |table: SectionTable| table.iter().map(|section| (section.virtual_address.get(LE), section.virtual_size.get(LE).max(section.size_of_raw_data.get(LE)), section.pointer_to_raw_data.get(LE) as usize)).collect::<Vec<_>>();
        fn header<P: ImageNtHeaders>(file: &PeFile<P>) -> Option<usize> {
            file.data_directories().get(pe::IMAGE_DIRECTORY_ENTRY_COM_DESCRIPTOR).map(|entry| entry.virtual_address.get(LE) as usize).filter(|address| *address != 0)
        }
        let (header, sections) = match PeFile64::parse(bytes) {
            Ok(file) => (header(&file)?, of(file.section_table())),
            Err(_) => {
                let file = PeFile32::parse(bytes).ok()?;
                (header(&file)?, of(file.section_table()))
            }
        };
        let place = |address: usize| sections.iter().find(|(start, size, _)| (*start as usize..*start as usize + *size as usize).contains(&address)).map(|(start, _, place)| address - *start as usize + place);
        let header = place(header)?;
        let root = place(four(bytes, header + 8)?)?;
        let resources = four(bytes, header + 24)? as u32;
        let root = bytes.get(root..)?;
        root.starts_with(b"BSJB").then_some(())?;
        let mut at = 16 + four(root, 12)?;
        let count = two(root, at + 2)?;
        at += 4;
        let (mut list, mut strings, mut users): (Option<&[u8]>, &[u8], &[u8]) = (None, &[], &[]);
        for _ in 0..count.min(20) {
            let (start, size) = (four(root, at)?, four(root, at + 4)?);
            let name = root.get(at + 8..)?.split(|byte| *byte == 0).next()?;
            let data = root.get(start..)?;
            let data = &data[..size.min(data.len())];
            match name {
                b"#~" | b"#-" => list = Some(data),
                b"#Strings" => strings = data,
                b"#US" => users = data,
                _ => {}
            }
            at += 8 + (name.len() + 4) / 4 * 4;
        }
        let list = list?;
        let wide = *list.get(6)?;
        let there = u64::from_le_bytes(*list.get(8..)?.first_chunk()?);
        let mut at = 24;
        let mut rows = [0; 64];
        for (table, rows) in rows.iter_mut().enumerate() {
            if there >> table & 1 != 0 {
                *rows = four(list, at)?;
                at += 4;
            }
        }
        at += if wide & 0x40 != 0 { 4 } else { 0 };
        let mut tables = Vec::new();
        for (table, columns) in TABLES.iter().enumerate() {
            let mut size = 0;
            let columns = columns.iter().map(|column| {
                let is_four = match column {
                    Two => false,
                    Four => true,
                    Text => wide & 1 != 0,
                    Guid => wide & 2 != 0,
                    Blob => wide & 4 != 0,
                    Row(other) => rows[*other] > 0xffff,
                    Any(bits, others) => others.iter().any(|other| rows[*other] >= 1 << (16 - bits)),
                };
                let start = size;
                size += if is_four { 4 } else { 2 };
                (start, is_four)
            }).collect();
            // A damaged file can claim more rows than it has room for.
            let rows = rows[table].min(list.len().saturating_sub(at) / size);
            tables.push(Table { rows, size, place: at, columns });
            at += rows * size;
        }
        let mut own = Self { bytes, sections, tables, list, strings, users, resources, methods: vec![], rows: vec![], addresses: HashMap::new() };
        own.find_methods();
        Some(own)
    }

    fn place(&self, address: usize) -> Option<usize> {
        self.sections.iter().find(|(start, size, _)| (*start as usize..*start as usize + *size as usize).contains(&address)).map(|(start, _, place)| address - *start as usize + place)
    }

    /// Rows are counted from 1.
    fn cell(&self, table: usize, row: usize, column: usize) -> usize {
        let Some(table) = self.tables.get(table).filter(|table| (1..=table.rows).contains(&row)) else { return 0 };
        let (start, is_four) = table.columns[column];
        let at = table.place + (row - 1) * table.size + start;
        if is_four { four(self.list, at) } else { two(self.list, at) }.unwrap_or(0)
    }

    fn text(&self, place: usize) -> &'a str {
        let own = self.strings.get(place..).and_then(|rest| rest.split(|byte| *byte == 0).next()).unwrap_or_default();
        std::str::from_utf8(own).unwrap_or("?")
    }

    fn full(&self, space: usize, name: usize) -> String {
        let (space, name) = (self.text(space), self.text(name));
        if space.is_empty() { name.to_owned() } else { format!("{space}.{name}") }
    }

    fn find_methods(&mut self) {
        let types = self.tables[2].rows;
        let count = self.tables[6].rows;
        let mut row = 1;
        // Each type begins where the one before it ends.
        for own in 1..=types {
            let end = if own == types { count + 1 } else { self.cell(2, own + 1, 5).min(count + 1) };
            let name = self.full(self.cell(2, own, 2), self.cell(2, own, 1));
            while row < end {
                let address = self.cell(6, row, 0);
                if let Some((start, _)) = (address != 0).then(|| self.body(address)).flatten() {
                    self.addresses.insert(row, start as u64);
                    self.methods.push(Method { name: format!("{name}::{}", self.text(self.cell(6, row, 3))), address: start as u64 });
                    self.rows.push(row);
                }
                row += 1;
            }
        }
    }

    /// Where the code of a method is in the file, and its size.
    fn body(&self, address: usize) -> Option<(usize, usize)> {
        let place = self.place(address)?;
        let first = *self.bytes.get(place)?;
        let (start, size) = if first & 3 == 2 { (place + 1, usize::from(first >> 2)) } else if first & 3 == 3 { (place + usize::from(*self.bytes.get(place + 1)? >> 4) * 4, four(self.bytes, place + 4)?) } else { return None };
        (start.checked_add(size)? <= self.bytes.len() && size > 0).then_some((start, size))
    }

    /// The name behind a number in the code, and the library it is from.
    fn name(&self, token: usize) -> (String, Option<String>) {
        let row = token & 0xff_ffff;
        match token >> 24 {
            1 => (self.full(self.cell(1, row, 2), self.cell(1, row, 1)), Some(self.library(row, 0))),
            2 => (self.full(self.cell(2, row, 2), self.cell(2, row, 1)), None),
            4 => (self.text(self.cell(4, row, 1)).to_owned(), None),
            6 => (self.text(self.cell(6, row, 3)).to_owned(), None),
            0x0a => {
                let parent = self.cell(0x0a, row, 0);
                let (kind, parent) = (parent & 7, parent >> 3);
                let (above, library) = match kind {
                    0 => self.name(0x0200_0000 | parent),
                    1 => self.name(0x0100_0000 | parent),
                    2 => (self.text(self.cell(0x1a, parent, 0)).to_owned(), None),
                    4 => ("…".to_owned(), None),
                    _ => (String::new(), None),
                };
                (format!("{above}::{}", self.text(self.cell(0x0a, row, 1))), library)
            }
            0x2b => {
                let own = self.cell(0x2b, row, 0);
                self.name(if own & 1 == 0 { 0x0600_0000 } else { 0x0a00_0000 } | own >> 1)
            }
            0x1b => ("type".to_owned(), None),
            _ => (format!("0x{token:08x}"), None),
        }
    }

    fn library(&self, row: usize, depth: usize) -> String {
        let scope = self.cell(1, row, 0);
        match scope & 3 {
            1 => self.text(self.cell(0x1a, scope >> 2, 0)).to_owned(),
            2 => self.text(self.cell(0x23, scope >> 2, 6)).to_owned(),
            // A type inside of another one.
            3 if depth < 20 => self.library(scope >> 2, depth + 1),
            _ => String::new(),
        }
    }

    fn literal(&self, token: usize) -> Option<String> {
        let own = self.users.get(token & 0xff_ffff..)?;
        let (size, skip) = length(own)?;
        let own = own.get(skip..skip + size)?;
        Some(String::from_utf16_lossy(&own.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>()))
    }

    pub fn version(&self) -> Option<String> {
        (self.tables[0x20].rows > 0).then(|| format!("{} {}.{}.{}.{}", self.text(self.cell(0x20, 1, 7)), self.cell(0x20, 1, 1), self.cell(0x20, 1, 2), self.cell(0x20, 1, 3), self.cell(0x20, 1, 4)))
    }

    /// What it uses from other libraries, also from those of Windows.
    pub fn uses(&self) -> Vec<Import> {
        let mut all = Vec::new();
        for row in 1..=self.tables[0x0a].rows {
            let (name, library) = self.name(0x0a00_0000 | row);
            if let Some(library) = library.filter(|library| !library.is_empty()) {
                all.push(Import { library, name, address: 0, is_late: false });
            }
        }
        for row in 1..=self.tables[0x1c].rows {
            all.push(Import { library: self.text(self.cell(0x1a, self.cell(0x1c, row, 3), 0)).to_lowercase(), name: self.text(self.cell(0x1c, row, 2)).to_owned(), address: 0, is_late: true });
        }
        all
    }

    /// Files in it, unpacked if they are packed in the usual way.
    pub fn resources(&self) -> Vec<(String, Cow<'a, [u8]>)> {
        let Some(start) = self.place(self.resources as usize).filter(|_| self.resources != 0) else { return vec![] };
        (1..=self.tables[0x28].rows).filter(|row| self.cell(0x28, *row, 3) == 0).filter_map(|row| {
            let at = start.checked_add(self.cell(0x28, row, 0))?;
            let own = self.bytes.get(at + 4..)?.get(..four(self.bytes, at)?)?;
            let name = self.text(self.cell(0x28, row, 2)).to_owned();
            // Libraries are often carried like this, so that a program is one file.
            if let Some(name) = name.strip_suffix(".compressed") {
                let mut found = Vec::new();
                let _ = flate2::read::DeflateDecoder::new(own).take(super::inside::MOST_ONE).read_to_end(&mut found);
                if !found.is_empty() {
                    return Some((name.to_owned(), Cow::Owned(found)));
                }
            }
            Some((name, Cow::Borrowed(own)))
        }).collect()
    }
}

/// Names of all steps from 0x00 on. The letter says what follows: b one byte, w two, i four, l eight, f and d numbers with a point, t a name, s a text, r and R a way, * many ways.
const STEPS: &str = "nop break ldarg.0 ldarg.1 ldarg.2 ldarg.3 ldloc.0 ldloc.1 ldloc.2 ldloc.3 stloc.0 stloc.1 stloc.2 stloc.3 ldarg.s/b ldarga.s/b starg.s/b ldloc.s/b ldloca.s/b stloc.s/b ldnull ldc.i4.m1 ldc.i4.0 ldc.i4.1 ldc.i4.2 ldc.i4.3 ldc.i4.4 ldc.i4.5 ldc.i4.6 ldc.i4.7 ldc.i4.8 ldc.i4.s/b ldc.i4/i ldc.i8/l ldc.r4/f ldc.r8/d - dup pop jmp/t call/t calli/t ret br.s/r brfalse.s/r brtrue.s/r beq.s/r bge.s/r bgt.s/r ble.s/r blt.s/r bne.un.s/r bge.un.s/r bgt.un.s/r ble.un.s/r blt.un.s/r br/R brfalse/R brtrue/R beq/R bge/R bgt/R ble/R blt/R bne.un/R bge.un/R bgt.un/R ble.un/R blt.un/R switch/* ldind.i1 ldind.u1 ldind.i2 ldind.u2 ldind.i4 ldind.u4 ldind.i8 ldind.i ldind.r4 ldind.r8 ldind.ref stind.ref stind.i1 stind.i2 stind.i4 stind.i8 stind.r4 stind.r8 add sub mul div div.un rem rem.un and or xor shl shr shr.un neg not conv.i1 conv.i2 conv.i4 conv.i8 conv.r4 conv.r8 conv.u4 conv.u8 callvirt/t cpobj/t ldobj/t ldstr/s newobj/t castclass/t isinst/t conv.r.un - - unbox/t throw ldfld/t ldflda/t stfld/t ldsfld/t ldsflda/t stsfld/t stobj/t conv.ovf.i1.un conv.ovf.i2.un conv.ovf.i4.un conv.ovf.i8.un conv.ovf.u1.un conv.ovf.u2.un conv.ovf.u4.un conv.ovf.u8.un conv.ovf.i.un conv.ovf.u.un box/t newarr/t ldlen ldelema/t ldelem.i1 ldelem.u1 ldelem.i2 ldelem.u2 ldelem.i4 ldelem.u4 ldelem.i8 ldelem.i ldelem.r4 ldelem.r8 ldelem.ref stelem.i stelem.i1 stelem.i2 stelem.i4 stelem.i8 stelem.r4 stelem.r8 stelem.ref ldelem/t stelem/t unbox.any/t - - - - - - - - - - - - - conv.ovf.i1 conv.ovf.u1 conv.ovf.i2 conv.ovf.u2 conv.ovf.i4 conv.ovf.u4 conv.ovf.i8 conv.ovf.u8 - - - - - - - refanyval/t ckfinite - - mkrefany/t - - - - - - - - - ldtoken/t conv.u2 conv.u1 conv.i conv.ovf.i conv.ovf.u add.ovf add.ovf.un mul.ovf mul.ovf.un sub.ovf sub.ovf.un endfinally leave/R leave.s/r stind.i conv.u";
/// The same after 0xfe.
const MORE_STEPS: &str = "arglist ceq cgt cgt.un clt clt.un ldftn/t ldvirtftn/t - ldarg/w ldarga/w starg/w ldloc/w ldloca/w stloc/w localloc - endfilter unaligned./b volatile. tail. initobj/t constrained./t cpblk initblk no./b rethrow - sizeof/t refanytype readonly.";

static NAMES: std::sync::LazyLock<(Vec<(&str, u8)>, Vec<(&str, u8)>)> = std::sync::LazyLock::new(|| {
    let split = |text: &'static str| text.split(' ').map(|word| word.split_once('/').map_or((word, 0), |(name, kind)| (name, kind.as_bytes()[0]))).collect();
    (split(STEPS), split(MORE_STEPS))
});

impl Managed for Assembly<'_> {
    fn methods(&self) -> &[Method] {
        &self.methods
    }

    fn bytes(&self) -> &[u8] {
        self.bytes
    }

    fn ops(&self, method: usize, with_text: bool) -> Vec<Op> {
        let Some((start, size)) = self.body(self.cell(6, self.rows[method], 0)) else { return vec![] };
        let code = &self.bytes[start..start + size.min(4 << 20)];
        let mut at = 0;
        let mut all = Vec::new();
        while let Some(first) = code.get(at) {
            let (code_at, names, number, base) = if *first == 0xfe { (at + 1, &NAMES.1, code.get(at + 1).copied().unwrap_or(0xff), 0x100) } else { (at, &NAMES.0, *first, 0) };
            let Some((name, kind)) = names.get(usize::from(number)).copied().filter(|(name, _)| *name != "-") else { break };
            let here = code_at + 1;
            let (mut word, mut note, mut callee) = (base + u64::from(number), None, None);
            let read = |size: usize| code.get(here..here + size).map(|bytes| bytes.iter().rev().fold(0u64, |all, byte| all << 8 | u64::from(*byte)));
            let mut target = None;
            let (length, operand) = match kind {
                0 => (0, String::new()),
                b'b' => (1, read(1).map(|value| if name.starts_with("ldc") { i64::from(value as i8).to_string() } else { value.to_string() }).unwrap_or_default()),
                b'w' => (2, read(2).unwrap_or(0).to_string()),
                b'i' => (4, (read(4).unwrap_or(0) as i32).to_string()),
                b'l' => (8, (read(8).unwrap_or(0) as i64).to_string()),
                b'f' => (4, f32::from_bits(read(4).unwrap_or(0) as u32).to_string()),
                b'd' => (8, f64::from_bits(read(8).unwrap_or(0)).to_string()),
                b'r' | b'R' => {
                    let size = if kind == b'r' { 1 } else { 4 };
                    let step = read(size).map_or(0, |value| if size == 1 { i64::from(value as i8) } else { i64::from(value as i32) });
                    let place = (start + here + size) as i64 + step;
                    target = u64::try_from(place).ok();
                    (size, format!("0x{place:x}"))
                }
                b'*' => {
                    let count = read(4).unwrap_or(0).min(100_000) as usize;
                    (4 + count * 4, format!("{count} ways"))
                }
                b's' => {
                    if with_text {
                        note = self.literal(read(4).unwrap_or(0) as usize).map(|text| format!("\"{}\"", text.chars().take(1000).collect::<String>()));
                    }
                    (4, String::new())
                }
                _ => {
                    let token = read(4).unwrap_or(0) as usize;
                    let is_call = matches!(name, "call" | "callvirt" | "newobj" | "jmp" | "ldftn" | "ldvirtftn");
                    let own = match token >> 24 { 6 => token & 0xff_ffff, 0x2b if self.cell(0x2b, token & 0xff_ffff, 0) & 1 == 0 => self.cell(0x2b, token & 0xff_ffff, 0) >> 1, _ => 0 };
                    let own = self.addresses.get(&own).copied();
                    if is_call {
                        callee = Some(match own { Some(address) => Callee::Own(address), None => Callee::Other(self.name(token).0) });
                    }
                    let text = if with_text { own.and_then(|address| self.methods.iter().find(|method| method.address == address)).map_or_else(|| self.name(token).0, |method| method.name.clone()) } else { String::new() };
                    (4, text)
                }
            };
            if kind == b'b' || kind == b'w' || kind == b'i' {
                word = word << 16 | read(length).unwrap_or(0) & 0xffff;
            }
            let size = here + length - at;
            if at + size > code.len() {
                break;
            }
            let flow = match name {
                "ret" | "throw" | "rethrow" | "endfinally" | "endfilter" | "jmp" => Flow::End,
                "br" | "br.s" | "leave" | "leave.s" => target.map_or(Flow::End, Flow::Jump),
                "switch" => Flow::Cases(code[here + 4..here + length].as_chunks::<4>().0.iter().filter_map(|step| u64::try_from((start + here + length) as i64 + i64::from(i32::from_le_bytes(*step))).ok()).collect(), true),
                _ => target.map_or(Flow::Next, Flow::Branch),
            };
            all.push(Op { address: (start + at) as u64, size, text: if with_text && !operand.is_empty() { Cow::Owned(format!("{name} {operand}")) } else { Cow::Borrowed(name) }, note, callee, flow, word });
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
        let place = |name: &str| NAMES.0.iter().position(|(own, _)| *own == name).unwrap();
        for (name, number) in [("ldnull", 0x14), ("dup", 0x25), ("call", 0x28), ("br", 0x38), ("switch", 0x45), ("add", 0x58), ("callvirt", 0x6f), ("ldstr", 0x72), ("throw", 0x7a), ("box", 0x8c), ("stelem.ref", 0xa2), ("unbox.any", 0xa5), ("conv.ovf.i1", 0xb3), ("refanyval", 0xc2), ("mkrefany", 0xc6), ("ldtoken", 0xd0), ("endfinally", 0xdc), ("conv.u", 0xe0)] {
            assert_eq!(place(name), number, "{name}");
        }
        assert_eq!((NAMES.1[0x15].0, NAMES.1[0x1a].0, NAMES.1[0x1e].0, NAMES.1.len()), ("initobj", "rethrow", "readonly.", 0x1f));
    }
}
