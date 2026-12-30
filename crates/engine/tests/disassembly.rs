//! The whole code of real programs, as one list and one drawing.

use std::{io, path::Path, time::Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use residue_analyze::code::{Loose, Wanted};
use residue_engine::{disassembly::{Only, Program, CodeRow}, reader::Reader};

const CURL: &str = r"C:\Windows\System32\curl.exe";

fn read(wanted: Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>> {
    Reader::new()?.part(Path::new(CURL), &[], wanted)
}

fn none(_: Vec<Wanted>) -> io::Result<Vec<Vec<Loose>>> {
    panic!("nothing has to be read for this")
}

#[test]
fn all_code_is_one_list() {
    let program = Program::new(Reader::new().unwrap().functions(Path::new(CURL), &[]).unwrap()).unwrap();
    let all = Only::default();
    let begun = Instant::now();
    let first = program.rows(&all, 0, 2000, read).unwrap();
    println!("{} rows, 2000 of them in {:?}", first.all, begun.elapsed());
    assert_eq!((first.rows.len(), first.functions as usize), (2000, program.functions.len()));
    assert!(matches!(&first.rows[0], CodeRow::Head { function: 0, .. }) && matches!(&first.rows[1], CodeRow::Step { is_first: true, .. }));
    // Parts that are cut anywhere fit together.
    let whole: Vec<CodeRow> = [(0, 7), (7, 1), (8, 700), (708, 1292)].into_iter().flat_map(|(start, count)| program.rows(&all, start, count, read).unwrap().rows).collect();
    assert_eq!(whole, first.rows);
    let end = program.rows(&all, first.all - 3, 100, read).unwrap();
    assert!(end.rows.len() == 3 && end.rows[2] == CodeRow::Space);
    assert!(program.rows(&all, first.all + 5, 100, none).unwrap().rows.is_empty());

    // An address leads to its row, wherever it is.
    for (place, row) in first.rows.iter().enumerate().skip(1).step_by(150) {
        let CodeRow::Step { step, .. } = row else { continue };
        // The first one of a function leads to its name.
        let expected = if matches!(first.rows[place - 1], CodeRow::Head { .. }) { place - 1 } else { place };
        assert_eq!(program.find(&all, &format!("{:#x}", step.address), None, read).unwrap().unwrap().row, expected as u64);
    }
    assert_eq!(program.find(&all, "0x7", None, read).unwrap(), None);
    let entry = program.find(&all, "entry", None, none).unwrap().unwrap();
    assert!(matches!(&program.rows(&all, entry.row, 1, none).unwrap().rows[0], CodeRow::Head { name, .. } if name == "entry"));
    // The next one with these words, and around the end.
    let one = program.find(&all, "createfilew", None, none).unwrap().unwrap();
    let two = program.find(&all, "createfilew", Some(one.row), none).unwrap().unwrap();
    assert!(two.row > one.row);
    assert_eq!(program.find(&all, "createfilew", Some(first.all), none).unwrap(), Some(one));

    // Only some of them, and pages.
    let some = Only { picked: vec![entry.function, 0], page: None };
    let few = program.rows(&some, 0, 5000, read).unwrap();
    assert_eq!((few.functions, few.rows.iter().filter(|row| matches!(row, CodeRow::Head { .. })).count()), (2, 2));
    assert_eq!(program.find(&some, "createfilew", None, none).unwrap(), None);
    let page = Only { picked: vec![], page: Some(1) };
    let second = program.rows(&page, 0, 1, none).unwrap();
    assert!(matches!(second.rows[0], CodeRow::Head { function: 100, .. }) && second.pages as usize == program.functions.len().div_ceil(100));
    // What is found says which page it is on.
    let there = program.find(&page, "entry", None, none).unwrap().unwrap();
    assert_eq!(there.page, entry.function / 100);
    let begins = program.rows(&Only { page: Some(there.page), ..Only::default() }, there.row, 1, none).unwrap();
    assert!(matches!(&begins.rows[0], CodeRow::Head { name, .. } if name == "entry"));
    let next = program.find(&page, "createfilew", Some(0), none).unwrap().unwrap();
    assert!(next.function > 100);

    // Who calls whom, from both sides.
    let busy = (0..program.functions.len() as u32).max_by_key(|function| program.functions[*function as usize].callers).unwrap();
    let ties = program.ties(busy).unwrap();
    assert_eq!(ties.callers.len(), (program.functions[busy as usize].callers as usize).min(500));
    assert!(program.ties(ties.callers[0].0).unwrap().calls.iter().any(|(other, ..)| *other == busy));
    assert!(program.ties(u32::MAX).is_none());
}

#[test]
fn all_code_is_one_drawing() {
    let program = Program::new(Reader::new().unwrap().functions(Path::new(CURL), &[]).unwrap()).unwrap();
    let begun = Instant::now();
    let all = Only::default();
    // Never too much at once, and everything is in one of the parts.
    let first = program.sheet(&all, None, None);
    assert!(first.part == 0 && first.parts > 3);
    let mut seen = Vec::new();
    for part in 0..first.parts {
        let own: Vec<u32> = STANDARD.decode(program.sheet(&all, Some(part), None).places).unwrap().as_chunks::<20>().0.iter().map(|one| u32::from_le_bytes([one[0], one[1], one[2], one[3]])).collect();
        assert!(own.iter().map(|function| program.functions[*function as usize].blocks).sum::<u32>() <= 2500);
        seen.extend(own);
    }
    seen.sort_unstable();
    assert!(seen.iter().copied().eq(0..program.functions.len() as u32));
    let entry = program.functions.iter().position(|function| function.name == "entry").unwrap() as u32;
    let sheet = program.sheet(&all, None, Some(entry));
    println!("part {} of {} on {} x {} in {:?}", sheet.part + 1, sheet.parts, sheet.width, sheet.height, begun.elapsed());
    let bytes = STANDARD.decode(&sheet.places).unwrap();
    let mut places: Vec<[i32; 5]> = bytes.as_chunks::<20>().0.iter().map(|one| std::array::from_fn(|place| i32::from_le_bytes(one[place * 4..place * 4 + 4].try_into().unwrap()))).collect();
    assert!(places.iter().any(|[function, ..]| *function as u32 == entry));
    assert!(places.iter().all(|[_, x, y, width, height]| *x >= 0 && *y >= 0 && x + width <= sheet.width && y + height <= sheet.height));
    places.sort_unstable_by_key(|[_, x, y, ..]| (*x, *y));
    assert!(places.windows(2).all(|pair| pair[0][1] != pair[1][1] || pair[0][2] + pair[0][4] < pair[1][2]), "nothing lies on something else");
    let used: f64 = places.iter().map(|[.., width, height]| f64::from(*width) * f64::from(*height)).sum();
    println!("{:.0}% used", used / f64::from(sheet.width) / f64::from(sheet.height) * 100.0);

    let drawn = program.drawn(&[places[0][0] as u32, u32::MAX]);
    let [_, _, _, width, height] = places[0];
    assert!(drawn.len() == 1 && drawn[0].blocks.iter().all(|(x, y, high, ..)| x + 340 <= width && y + high <= height));
    assert!(drawn[0].ways.iter().any(|(.., is_back)| !is_back));
    let steps = program.steps(&[(drawn[0].function, 0)], read).unwrap();
    assert_eq!((steps[0].len() as u32, steps[0][0].address), (drawn[0].blocks[0].4.min(400), drawn[0].blocks[0].3));
    assert!(program.steps(&[(u32::MAX, 0)], none).is_err());
}
