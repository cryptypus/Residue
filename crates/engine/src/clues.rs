//! Everything a run gives away about whoever made the file: from the file itself, from what it wrote, and from its memory.

use std::{collections::BTreeMap, path::{Path, PathBuf}};

use residue_analyze::{Clue, ClueKind, Mentions};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{findings::Findings, reader::Reader, sandboxed::Run, timeline::Timeline};

const MOST: usize = 2000;
const MOST_FILES: usize = 1000;
const LARGEST: u64 = 64 << 20;

/// A clue, and everywhere it was found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Trace {
    pub kind: ClueKind,
    pub value: String,
    pub note: String,
    pub from: Vec<String>,
}

#[derive(Default)]
struct Heap(BTreeMap<(ClueKind, String), (String, Vec<String>)>);

impl Heap {
    fn add(&mut self, clue: Clue, from: &str) {
        if self.0.len() >= MOST && !self.0.contains_key(&(clue.kind, clue.value.clone())) {
            return;
        }
        let (note, all) = self.0.entry((clue.kind, clue.value)).or_default();
        if note.is_empty() {
            *note = clue.note;
        }
        if all.len() < 20 && !all.iter().any(|known| known == from) {
            all.push(from.to_owned());
        }
    }
}

/// Without its port, in lower case.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.rsplit_once('@').map_or(host, |(_, host)| host).split(':').next().unwrap_or_default().to_lowercase()
}

/// Files with the names they had, such as the sample and what it dropped.
pub fn gather(files: &[(String, PathBuf)], run: &Run, timeline: Option<&Timeline>) -> (Vec<Trace>, Vec<String>) {
    let (mut heap, mut gaps) = (Heap::default(), vec![]);
    // Written down inside of it, and also where it really went to.
    let asked: Vec<String> = run.requests.iter().flat_map(|request| [request.host.to_lowercase(), request.address.clone()]).filter(|host| !host.is_empty()).collect();
    let servers = |mentions: &Mentions, from: &str, heap: &mut Heap| {
        for address in mentions.urls.iter().map(|url| (host_of(url), url)).chain(mentions.addresses.iter().map(|address| (host_of(address), address))).filter(|(host, _)| asked.contains(host)).map(|(_, address)| address) {
            heap.add(Clue { kind: ClueKind::Server, value: residue_core::mask::address(address), note: String::new() }, from);
        }
    };
    // Empty files have no clues.
    let non_empty: Vec<&(String, PathBuf)> = files.iter().filter(|(_, path)| !std::fs::metadata(path).is_ok_and(|about| about.len() == 0)).collect();
    let there: Vec<&(String, PathBuf)> = non_empty.iter().copied().filter(|(_, path)| std::fs::metadata(path).is_ok_and(|about| about.len() <= LARGEST)).take(MOST_FILES).collect();
    if there.len() < non_empty.len() {
        gaps.push(match non_empty.len() - there.len() { 1 => "1 file was not searched for clues".into(), many => format!("{many} files were not searched for clues") });
    }
    match Reader::new() {
        Err(error) => gaps.push(error.to_string()),
        Ok(reader) => for ((name, _), looked) in there.iter().zip(reader.memory(&there.iter().map(|(_, path)| path.as_path()).collect::<Vec<&Path>>(), &[])) {
            servers(&looked.mentions, name, &mut heap);
            looked.clues.into_iter().for_each(|clue| heap.add(clue, name));
            gaps.extend(looked.problems.iter().map(|why| format!("{name}: {why}")));
        },
    }
    if let Some(timeline) = timeline {
        for (process, clue) in timeline.clues() {
            heap.add(clue, &format!("Memory of {process}"));
        }
        for word in timeline.words_in_memory() {
            let one = Mentions { urls: vec![word.text], ..Mentions::default() };
            servers(&one, &format!("Memory of {}", word.process), &mut heap);
        }
    }
    (heap.0.into_iter().map(|((kind, value), (note, from))| Trace { kind, value, note, from }).collect(), gaps)
}

/// The names that rules give it. They change with the rules, so they are never kept.
pub fn families(found: &Findings) -> Vec<Trace> {
    let mut all: Vec<Trace> = vec![];
    for finding in found.findings.iter().filter(|finding| !finding.family.is_empty()) {
        match all.iter_mut().find(|trace| trace.value == finding.family) {
            Some(trace) => trace.from.extend(finding.targets.iter().cloned()),
            None => all.push(Trace { kind: ClueKind::Family, value: finding.family.clone(), note: finding.title.clone(), from: finding.targets.clone() }),
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_found_in_every_address() {
        for (url, host) in [("https://Fern.example:8443/a?b", "fern.example"), ("ftp://a:b@fern.example/x", "fern.example"), ("10.0.0.1:80", "10.0.0.1"), ("fern.example", "fern.example")] {
            assert_eq!(host_of(url), host);
        }
    }

    #[test]
    fn empty_files_are_no_gap() {
        let folder = std::env::temp_dir().join(format!("RSTest_clues_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&folder);
        let empty = folder.join("empty.bin");
        let missing = folder.join("missing.bin");
        std::fs::write(&empty, b"").unwrap();
        let (_, gaps) = gather(&[("empty.bin".into(), empty.clone())], &Run::default(), None);
        assert!(gaps.is_empty(), "{gaps:?}");
        let (_, gaps) = gather(&[("empty.bin".into(), empty), ("missing.bin".into(), missing)], &Run::default(), None);
        assert_eq!(gaps, vec!["1 file was not searched for clues"]);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
