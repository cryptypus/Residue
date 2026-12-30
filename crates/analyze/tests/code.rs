use std::{fs, path::Path, time::Instant};

use residue_analyze::code::{self, Way};

fn read(name: &str) -> Vec<u8> {
    fs::read(Path::new(r"C:\Windows").join(name)).unwrap()
}

#[test]
fn functions_are_found_in_both_kinds_of_programs() {
    for (name, least) in [(r"System32\curl.exe", 1000), (r"SysWOW64\curl.exe", 1000), (r"System32\version.dll", 20)] {
        let bytes = read(name);
        let begun = Instant::now();
        let code = code::functions(&bytes);
        println!("{name}: {} functions in {:?}", code.functions.len(), begun.elapsed());
        assert!(code.functions.len() >= least && code.gaps.is_empty(), "{name}: {} {:?}", code.functions.len(), code.gaps);
        let entry = code.functions.iter().find(|function| function.name == "entry").or_else(|| code.functions.first()).unwrap();
        let listing = code::listing(&bytes, entry.address).unwrap();
        assert_eq!(listing.function.blocks as usize, listing.blocks.len());
        assert!(!listing.blocks[0].steps[0].text.is_empty());
        // Every way leads to a piece that is there.
        let busy = code.functions.iter().max_by_key(|function| function.blocks).unwrap();
        let listing = code::listing(&bytes, busy.address).unwrap();
        assert!(listing.blocks.iter().flat_map(|block| &block.next).all(|(_, target)| listing.blocks.iter().any(|block| block.address == *target)));
        assert!(listing.blocks.iter().any(|block| block.next.iter().any(|(way, _)| *way == Way::Yes)));
        // No instruction is in two of them.
        let mut all: Vec<u64> = listing.blocks.iter().flat_map(|block| &block.steps).map(|step| step.address).collect();
        let before = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(before, all.len());
        println!("{name}: {} has {} blocks, {} cases", busy.name, busy.blocks, listing.blocks.iter().flat_map(|block| &block.next).filter(|(way, _)| *way == Way::Case).count());
    }
}

#[test]
fn names_texts_and_callers_are_shown() {
    let bytes = read(r"System32\curl.exe");
    let code = code::functions(&bytes);
    let user = code.functions.iter().find(|function| function.uses.iter().any(|name| name == "CreateFileW") && function.steps > 5).unwrap();
    let listing = code::listing(&bytes, user.address).unwrap();
    assert!(listing.blocks.iter().flat_map(|block| &block.steps).any(|step| step.note.as_deref() == Some("CreateFileW")));
    let called = code.functions.iter().filter(|function| function.callers > 0).max_by_key(|function| function.callers).unwrap();
    assert_eq!(code::listing(&bytes, called.address).unwrap().callers.len(), (called.callers as usize).min(500));
    assert!(code::listing(&bytes, 7).is_err());
}

#[test]
fn a_program_is_like_itself_and_like_its_other_version() {
    let (curl, version) = (read(r"System32\curl.exe"), read(r"System32\version.dll"));
    let same = code::alike(&curl, &curl);
    assert!(same.share > 97 && same.pairs.iter().filter(|pair| pair.alike == 100).count() * 100 > same.pairs.len() * 97, "{}", same.share);
    let different = code::alike(&curl, &version);
    assert!(different.share < 15, "{}", different.share);
}

#[test]
fn damaged_programs_end_nothing() {
    let whole = read(r"System32\version.dll");
    assert_eq!(code::functions(b"MZ nothing").gaps.len(), 1);
    // Every time other bytes are wrong, always the same ones in each run.
    let mut seed = 7u64;
    let mut next = || { seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407); (seed >> 33) as usize };
    for _ in 0..150 {
        let mut bytes = whole.clone();
        for _ in 0..20 {
            let (place, value) = (next() % if next() % 2 == 0 { 1024 } else { whole.len() }, next() as u8);
            bytes[place] = value;
        }
        bytes.truncate(whole.len() - next() % whole.len() / 4);
        code::functions(&bytes);
        residue_analyze::bytes_named(&bytes, "RSTest_x.dll");
    }
}
