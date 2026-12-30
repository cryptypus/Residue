#![cfg_attr(windows, windows_subsystem = "windows")]

//! The isolated reader. It has no rights at all, so it can only read what it was given and answer.

use std::{
    borrow::Cow,
    fs::File,
    io::{self, Read, Write},
    time::{Duration, Instant},
};

use boreal::{Compiler, MetadataValue, Scanner, compiler::CompilerParams, scanner::{ScanError, ScanParams, ScanResult}};
use base64::{Engine, engine::general_purpose::STANDARD};
use memmap2::Mmap;
use residue_analyze::memory;
use residue_worker::{Answer, Match, PART, Task, Wish, YaraRule};

/// Rules look at this much of a file.
const MOST_SCANNED: usize = 512 << 20;
/// And at this much of each file inside, for so long.
const MOST_INSIDE: usize = 64 << 20;
const MOST_TIME: Duration = Duration::from_secs(20);
const MOST_MATCHES: usize = 2000;
const MOST_LINES: usize = 500_000;
const LONGEST_LINE: usize = 2000;

fn say(answer: &Answer) {
    let mut out = io::stdout().lock();
    if serde_json::to_writer(&mut out, answer).and_then(|()| out.write_all(b"\n").map_err(serde_json::Error::io)).is_err() {
        // Nobody listens any more.
        std::process::exit(2);
    }
    let _ = out.flush();
}

/// Files that others have opened, by the numbers in the command line.
#[cfg(windows)]
#[allow(unsafe_code)]
fn files() -> Vec<File> {
    use std::os::windows::io::FromRawHandle;
    // SAFETY: the app has put exactly these handles into this process, and each of them is used once.
    std::env::args().skip(1).filter_map(|number| number.parse::<usize>().ok()).map(|number| unsafe { File::from_raw_handle(number as *mut _) }).collect()
}

/// Files that others have opened, by file descriptors on Unix.
#[cfg(unix)]
#[allow(unsafe_code)]
fn files() -> Vec<File> {
    use std::os::unix::io::FromRawFd;
    // SAFETY: the parent passes open file descriptor numbers that this worker owns once.
    std::env::args().skip(1).filter_map(|arg| {
        if let Ok(fd) = arg.parse::<i32>() {
            Some(unsafe { File::from_raw_fd(fd) })
        } else {
            File::open(arg).ok()
        }
    }).collect()
}

fn about(scanner: &Scanner, name: &str, file: &str, tags: Vec<String>, metadata: &[boreal::Metadata]) -> YaraRule {
    let mut rule = YaraRule { name: name.to_owned(), file: file.to_owned(), description: String::new(), level: String::new(), techniques: vec![], family: String::new(), labels: vec![] };
    let mut words = tags;
    for entry in metadata {
        let key = scanner.get_string_symbol(entry.name).to_lowercase();
        let value = match entry.value {
            MetadataValue::Bytes(text) => String::from_utf8_lossy(scanner.get_bytes_symbol(text)).into_owned(),
            MetadataValue::Integer(number) => number.to_string(),
            MetadataValue::Boolean(is) => is.to_string(),
        };
        match key.as_str() {
            "triage_description" => rule.description = value.chars().take(1000).collect(),
            "description" | "desc" if rule.description.is_empty() => rule.description = value.chars().take(1000).collect(),
            "triage_family" | "family" | "malware_family" | "malware" => rule.family = value.trim().chars().filter(|letter| !letter.is_control()).take(80).collect(),
            "triage_tags" | "tags" => {
                rule.labels.extend(value.split([',', ' ', ';']).map(|label| label.trim().to_lowercase()).filter(|label| (2..=40).contains(&label.len()) && label.chars().all(|letter| letter.is_alphanumeric() || letter == '-' || letter == '_')).take(20));
                words.push(value);
            }
            // From 1 to 10.
            "triage_score" => rule.level = match value.parse::<i64>().unwrap_or(5) { ..=1 => "info", 2..=4 => "low", 5..=6 => "medium", 7..=8 => "high", _ => "critical" }.to_owned(),
            "severity" | "level" | "threat_level" => rule.level = match value.parse::<i64>() {
                Ok(number) => match number { ..=25 => "low", 26..=50 => "medium", 51..=75 => "high", _ => "critical" }.to_owned(),
                Err(_) => value.to_lowercase(),
            },
            // The usual one, from 0 to 100.
            "score" if rule.level.is_empty() => rule.level = match value.parse::<i64>().unwrap_or(60) { ..=39 => "low", 40..=59 => "medium", 60..=79 => "high", _ => "critical" }.to_owned(),
            _ => words.push(value),
        }
    }
    // Its author can write anything there.
    if !["info", "low", "medium", "high", "critical"].contains(&rule.level.as_str()) {
        rule.level = "medium".to_owned();
    }
    for word in words.iter().flat_map(|text| text.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '.' && letter != '_')) {
        let word = word.trim_matches('.').to_uppercase().replace('_', ".");
        let is_technique = word.strip_prefix('T').is_some_and(|rest| rest.len() >= 4 && rest.chars().take(4).all(|digit| digit.is_ascii_digit()) && rest.chars().skip(4).all(|letter| letter == '.' || letter.is_ascii_digit()));
        if is_technique && !rule.techniques.contains(&word) {
            rule.techniques.push(word);
        }
    }
    rule
}

fn compile(rules: &[(String, String)]) -> Scanner {
    let mut problems = Vec::new();
    // One broken file would take the others with it.
    let mut compiler = Compiler::new();
    compiler.set_params(CompilerParams::default().disable_includes(true));
    for (name, text) in rules {
        let mut trial = Compiler::new();
        trial.set_params(CompilerParams::default().disable_includes(true));
        match trial.add_rules_str_in_namespace(text, name) {
            Ok(_) => drop(compiler.add_rules_str_in_namespace(text, name)),
            Err(error) => problems.push((name.clone(), error.to_string().chars().filter(|letter| !letter.is_control()).take(300).collect())),
        }
    }
    let mut scanner = compiler.finalize();
    scanner.set_scan_params(ScanParams::default().compute_full_matches(true).match_max_length(64).string_max_nb_matches(20).timeout_duration(Some(Duration::from_secs(60))));
    let found = scanner.rules().map(|rule| about(&scanner, rule.name, rule.namespace, rule.tags.iter().map(|tag| scanner.get_string_symbol(*tag).to_owned()).collect(), rule.metadatas)).collect();
    say(&Answer::Rules { found, problems });
    scanner
}

/// What fits, and why not everything was compared.
fn scan(scanner: &Scanner, bytes: &[u8], inside: &str) -> (Vec<Match>, Option<String>) {
    let (result, problem) = match scanner.scan_mem(bytes) {
        Ok(result) => (result, None),
        Err((error, result)) => (result, Some(if matches!(error, ScanError::Timeout) { "The rules took too long".into() } else { error.to_string() })),
    };
    (matches(scanner, &result, inside), problem)
}

fn matches(scanner: &Scanner, result: &ScanResult, inside: &str) -> Vec<Match> {
    result.rules.iter().map(|rule| Match {
        rule: about(scanner, rule.name, rule.namespace, rule.tags.iter().map(|tag| scanner.get_string_symbol(*tag).to_owned()).collect(), rule.metadatas),
        inside: inside.to_owned(),
        places: rule.matches.iter().flat_map(|text| text.matches.iter().map(|place| (format!("${}", text.name), place.base + place.offset, String::from_utf8_lossy(&place.data).chars().map(|letter| if letter.is_control() || letter == '\u{fffd}' { '·' } else { letter }).collect()))).take(50).collect(),
    }).collect()
}

/// The lines of a text. Very long ones are cut into several.
fn lines(bytes: &[u8]) -> (Vec<String>, bool) {
    let mut all = Vec::new();
    for line in residue_analyze::text_of(bytes).lines() {
        let letters: Vec<char> = line.chars().map(|letter| if letter.is_control() && letter != '\t' { '·' } else { letter }).collect();
        if letters.is_empty() {
            all.push(String::new());
        }
        all.extend(letters.chunks(LONGEST_LINE).map(|part| part.iter().collect::<String>()));
        if all.len() >= MOST_LINES {
            return (all, false);
        }
    }
    (all, true)
}

/// Everything about one file. The rules also look at what is inside.
fn report(place: usize, bytes: &[u8], name: &str, scanner: Option<&Scanner>) {
    let (mut found, mut problems) = (Vec::new(), Vec::new());
    if let Some(scanner) = scanner {
        let (matches, problem) = scan(scanner, &bytes[..bytes.len().min(MOST_SCANNED)], "");
        found = matches;
        problems.extend(problem);
    }
    let (mut spent, mut left_out) = (Duration::ZERO, 0);
    let report = residue_analyze::look(bytes, name, &mut |inner| if let (Some(scanner), Ok(own)) = (scanner, &inner.bytes) {
        if spent > MOST_TIME || found.len() > MOST_MATCHES || own.len() > MOST_INSIDE {
            left_out += 1;
            return;
        }
        let begun = Instant::now();
        let (matches, problem) = scan(scanner, own, inner.name);
        found.extend(matches);
        if problem.is_some() {
            left_out += 1;
        }
        spent += begun.elapsed();
    });
    if left_out > 0 {
        problems.push(format!("The rules did not see {left_out} of the files inside"));
    }
    say(&Answer::Matches(place, found));
    say(&Answer::Report(place, Box::new(report)));
    problems.into_iter().for_each(|why| say(&Answer::Failed(place, why)));
}

fn answer(place: usize, bytes: &[u8], name: &str, wish: &Wish, scanner: Option<&Scanner>) {
    if matches!(wish, Wish::Nothing | Wish::Memory) {
        let clues = residue_analyze::extract::clues(&bytes[..bytes.len().min(MOST_INSIDE)], name);
        if !clues.is_empty() {
            say(&Answer::Clues(place, clues));
        }
    }
    match *wish {
        Wish::Report => report(place, bytes, name, scanner),
        Wish::Memory => say(&Answer::Memory(place, residue_analyze::mentions(bytes), residue_analyze::memory::programs(bytes))),
        _ => {}
    }
    match *wish {
        Wish::Nothing | Wish::Memory => if let Some(scanner) = scanner {
            let (matches, problem) = scan(scanner, &bytes[..bytes.len().min(MOST_SCANNED)], "");
            say(&Answer::Matches(place, matches));
            problem.into_iter().for_each(|why| say(&Answer::Failed(place, why)));
        },
        Wish::Texts => { let (all, is_whole) = residue_analyze::texts::texts(bytes); say(&Answer::Texts(all, is_whole)); }
        Wish::Functions => say(&Answer::Functions(residue_analyze::code::functions(bytes))),
        Wish::Part(ref wanted) => say(&match residue_analyze::code::part(bytes, wanted) { Ok(part) => Answer::Part(part), Err(why) => Answer::Failed(place, why) }),
        Wish::Lines => { let (all, is_whole) = lines(bytes); say(&Answer::Lines(all, is_whole)); }
        Wish::Bytes(from) => {
            let from = usize::try_from(from).unwrap_or(usize::MAX).min(bytes.len());
            say(&Answer::Bytes(STANDARD.encode(&bytes[from..bytes.len().min(from + PART)]), bytes.len() as u64));
        }
        Wish::Whole => {
            let all = bytes.len() as u64;
            if bytes.is_empty() {
                say(&Answer::Bytes(String::new(), all));
            }
            bytes.chunks(PART).for_each(|part| say(&Answer::Bytes(STANDARD.encode(part), all)));
        }
        Wish::Find(from, ref words) => {
            let rest = bytes.get(usize::try_from(from).unwrap_or(usize::MAX)..).unwrap_or_default();
            say(&Answer::Place(words.iter().filter(|word| !word.is_empty()).filter_map(|word| memchr::memmem::find(rest, word)).min().map(|at| at as u64 + from)));
        }
        // Needs two of them.
        Wish::Alike | Wish::Report => {}
    }
}

/// The whole file, without reading it first.
#[allow(unsafe_code)]
fn open(file: &File) -> io::Result<Option<Mmap>> {
    // Windows does not do this with nothing.
    if file.metadata()?.len() == 0 {
        return Ok(None);
    }
    // SAFETY: nobody can shorten the file meanwhile. If its bytes change or its disk goes, only this process is wrong or ends.
    unsafe { Mmap::map(file) }.map(Some)
}

fn main() {
    let files = files();
    let mut text = Vec::new();
    if io::stdin().read_to_end(&mut text).is_err() {
        std::process::exit(3);
    }
    let Ok(task) = serde_json::from_slice::<Task>(&text) else { std::process::exit(3) };
    drop(text);
    if let Some(password) = task.password.clone().filter(|password| !password.is_empty()) {
        residue_analyze::inside::unlock_with(password);
    }
    let scanner = (!task.rules.is_empty()).then(|| compile(&task.rules));
    let mut first: Option<Vec<u8>> = None;
    for (place, file) in files.into_iter().enumerate() {
        say(&Answer::Begin(place));
        let name = task.names.get(place).map_or("", String::as_str);
        let map = match open(&file) {
            Ok(map) => map,
            Err(error) => { say(&Answer::Failed(place, error.to_string())); continue; }
        };
        let bytes = map.as_deref().unwrap_or_default();
        // Only the first file has something inside that is meant.
        let (bytes, name) = if task.inside.is_empty() || place > 0 {
            (Cow::Borrowed(bytes), name.to_owned())
        } else {
            match residue_analyze::inside::find(bytes, name, &task.inside) {
                Ok((bytes, name)) => (Cow::Owned(bytes), name),
                Err(error) => { say(&Answer::Failed(place, error.to_string())); continue; }
            }
        };
        // Memory is shown as it was, but taken apart like a program.
        let bytes = match (&task.wish, memory::readable(&bytes, &name)) {
            (Wish::Functions | Wish::Part(_) | Wish::Alike, _) if let Some(dressed) = memory::dressed(&bytes, &name) => Cow::Owned(dressed),
            (Wish::Report | Wish::Functions | Wish::Part(_) | Wish::Alike, Cow::Owned(made)) => Cow::Owned(made),
            _ => bytes,
        };
        if task.wish != Wish::Alike {
            answer(place, &bytes, &name, &task.wish, scanner.as_ref());
        } else if let Some(first) = &first {
            say(&Answer::Alike(residue_analyze::code::alike(first, &bytes)));
        } else {
            first = Some(bytes.into_owned());
        }
    }
}
