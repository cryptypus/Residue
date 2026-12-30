//! A timeline from the sandbox was written by a machine that may be in foreign hands. Whatever is in it, looking at it must not fail.

use std::{env, fs, panic::{AssertUnwindSafe, catch_unwind}, path::Path, sync::Arc};

use residue_core::{record::Call, steps::{Action, Origin, Step}};
use residue_engine::{lists::Query, timeline::{Depth, New, Participant, Timeline}};
use residue_rules::Book;

/// The same numbers every time.
struct Chance(u64);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % most.max(1) as u64) as usize
    }
}

fn good(folder: &Path) {
    let timeline = Timeline::create(folder, false).unwrap();
    for (id, path) in [(10, r"C:\a\setup.exe"), (11, r"C:\t\new.exe"), (12, r"C:\b\other.exe")] {
        timeline.join(Participant { id, parent: 10, name: path.rsplit('\\').next().unwrap().into(), path: path.into(), depth: Depth::Whole, unwatched: vec![], exit: None, via: None }).unwrap();
    }
    timeline.write(|add| {
        for (time, action) in Action::ALL.iter().cycle().take(600).enumerate() {
            let call = Call { thread: 1, spec: (time % 90) as u16, start: 1, end: 900 + time as u64, result: time as u64 * 77, args: std::array::from_fn(|place| [0x7ff0_0000_0000, 0x10_0000][place % 2] + place as u64), count: 14, frames: vec![0x7ff0_0000_1000 + time as u64 % 9, 0x1400_0000], names: vec![] };
            let target = [r"C:\t\new.exe", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "10.0.0.2:443", "other.exe 12", "host.example"][time % 5];
            add(New { time: time as u64 * 90_000, process: (time % 3) as u16, thread: 4, origin: Origin::App, step: Step { note: ["", "10.0.0.2", "new.exe --x"][time % 3].into(), amount: [0, 11, 900][time % 3], ..Step::new(*action, target) }, call: Some(&call) });
        }
    }).unwrap();
    timeline.finish().unwrap();
}

/// Everything the window can ask for.
fn look(folder: &Path, book: &Arc<Book>) -> bool {
    if Timeline::settle(folder, &Default::default()).is_err() {
        return false;
    }
    let Ok(timeline) = Timeline::open_foreign(folder) else { return false };
    for query in [Query::default(), Query { search: "new -other".into(), descending: true, start: usize::MAX, ..Query::default() }, Query { search: "time:>1 target:run".into(), ..Query::default() }] {
        let page = timeline.page(&query);
        for row in page.iter().flat_map(|page| &page.rows) {
            timeline.detail(row.index);
        }
        timeline.indexes(&query);
        timeline.text(&query, &[]);
        timeline.text(&query, &[0, usize::MAX]);
    }
    timeline.graph();
    for name in [r"C:\t\new.exe", "10.0.0.2:443", "new.exe 11", ""] {
        timeline.links(name);
    }
    timeline.findings(book);
    timeline.held();
    timeline.words_in_memory();
    true
}

fn damage(folder: &Path, chance: &mut Chance) {
    let extremes = [0, 1, 0x7f, 0xff, 0xffff, 0x7fff_ffff, 0xffff_ffff, i64::MAX as u64, u64::MAX, u64::MAX - 1];
    for _ in 0..=chance.below(4) {
        let path = folder.join(["steps", "steps", "names", "stacks", "details", "about.json"][chance.below(6)]);
        let mut bytes = fs::read(&path).unwrap();
        let place = chance.below(bytes.len());
        match chance.below(6) {
            0 => bytes.truncate(place),
            1 => bytes.iter_mut().skip(place).take(48).for_each(|byte| *byte = chance.below(256) as u8),
            2 if !bytes.is_empty() => bytes[place] ^= 1 << chance.below(8),
            3 => {
                let part = bytes[place..(place + 200).min(bytes.len())].to_vec();
                bytes.splice(place..place, part);
            }
            // A number, where numbers are.
            _ if path.ends_with("about.json") => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let numbers: Vec<_> = text.match_indices(|letter: char| letter.is_ascii_digit()).map(|(place, _)| place).collect();
                if let Some(from) = numbers.get(chance.below(numbers.len())) {
                    let to = text[*from..].find(|letter: char| !letter.is_ascii_digit()).map_or(text.len(), |length| from + length);
                    bytes = format!("{}{}{}", &text[..*from], extremes[chance.below(extremes.len())], &text[to..]).into_bytes();
                }
            }
            _ => {
                let at = place / 8 * 8;
                if let Some(number) = bytes.get_mut(at..at + 8) {
                    number.copy_from_slice(&extremes[chance.below(extremes.len())].to_le_bytes());
                }
            }
        }
        fs::write(path, bytes).unwrap();
    }
}

#[test]
fn a_hostile_timeline_ends_nothing() {
    let rounds: u64 = env::var("RESIDUE_ROUNDS").ok().and_then(|rounds| rounds.parse().ok()).unwrap_or(400);
    let root = env::temp_dir().join(format!("RSTest_Hostile_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let book = Arc::new(Book::load(None, &Default::default()));
    good(&root.join("good"));
    let copy = |name: &str| {
        let folder = root.join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        for entry in fs::read_dir(root.join("good")).unwrap().flatten().filter(|entry| entry.path().is_file()) {
            fs::copy(entry.path(), folder.join(entry.file_name())).unwrap();
        }
        folder
    };
    assert!(look(&copy("whole"), &book));
    let (mut opened, mut failed) = (0, Vec::new());
    for round in 0..rounds {
        let folder = copy("damaged");
        damage(&folder, &mut Chance((round + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        match catch_unwind(AssertUnwindSafe(|| look(&folder, &book))) {
            Ok(is_open) => opened += u64::from(is_open),
            Err(_) => failed.push(round),
        }
    }
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(failed, [0; 0], "rounds that failed");
    // Otherwise nothing was looked at.
    assert!(opened > rounds / 4, "{opened} of {rounds} were opened");
}
