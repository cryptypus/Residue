//! A finished recording as one file: a page to read, JSON, or STIX 2.1 for other tools.

use std::{collections::{BTreeMap, HashMap, HashSet}, fmt::Write as _, fs::{self, File}, io::{self, Read}, path::Path};

use base64::Engine as _;
use residue_core::{activity::Contact, compare::{Kind, What}, steps::Action};
use residue_rules::Level;
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

use crate::{
    Setup,
    findings::{Finding, Findings},
    graph::{Edge, EdgeKind, Graph, Node, NodeKind},
    lists::{Query, name_of},
    recording::{Brief, Recording, Recordings},
    rulebook::Rules,
    clues::Trace,
    sandboxed::{Request, Run, Shot, Touched},
    store,
    timeline::{PER_SECOND, Participant},
};

/// Longer lists are cut, and the report says so.
const MOST_ROWS: usize = 1000;
const MOST_SHOTS: usize = 40;
/// Files are read to get their sums, up to these limits.
const MOST_SUMS: usize = 500;
const MOST_BYTES: u64 = 2 << 30;
const LARGEST: u64 = 512 << 20;
const BARS: usize = 120;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Left {
    path: String,
    size: u64,
    /// Null if it is gone or was too large to read.
    sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    path: String,
    kind: Kind,
    what: What,
}

/// A step that says something.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    /// Microseconds since the start.
    time: u64,
    process: String,
    action: Action,
    target: String,
    note: String,
    /// The findings it belongs to.
    findings: Vec<String>,
}

/// Everything a report can say.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dossier {
    made_by: String,
    recording: Recording,
    summary: Brief,
    findings: Vec<Finding>,
    graph: Graph,
    /// The most telling steps, not all of them.
    events: Vec<Event>,
    files: Vec<Left>,
    changes: Vec<Changed>,
    contacts: Vec<Contact>,
    requests: Vec<Request>,
    /// Wallets, servers, letters and the names of malware.
    clues: Vec<Trace>,
    /// Files that were put there for it to find.
    planted: Vec<Touched>,
    screens: Vec<Shot>,
    /// Why something may be missing.
    gaps: Vec<String>,
    /// Steps over time, for the picture.
    #[serde(skip)]
    bars: Vec<usize>,
    #[serde(skip)]
    pictures: Vec<Vec<u8>>,
    /// What stands in front of the paths of the person who made it.
    #[serde(skip)]
    profile: Option<String>,
}

fn sum(path: &Path) -> io::Result<String> {
    let (mut file, mut sum, mut piece) = (File::open(path)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut piece)? {
            0 => return Ok(sum.finalize().iter().map(|byte| format!("{byte:02x}")).collect()),
            count => sum.update(&piece[..count]),
        }
    }
}

impl Dossier {
    pub fn gather(setup: &Setup, rules: &Rules, id: &str) -> io::Result<Self> {
        let recordings = Recordings::new(setup);
        let recording = recordings.get(id)?;
        let summary = recordings.summarize(id, rules)?;
        let mut gaps = Vec::new();
        let run: Run = if recording.sandbox.is_some() { store::read_json(&recordings.timeline_folder(id)?.with_file_name("run.json")).unwrap_or_default() } else { Run::default() };
        let activity = recordings.activity(id).unwrap_or_default();
        let timeline = recordings.timeline(id).ok();
        let (mut found, mut graph, mut events, mut bars) = (Findings::default(), Graph { nodes: vec![], edges: vec![], left_out: 0 }, Vec::new(), vec![0; BARS]);
        if let Some(timeline) = &timeline {
            found = timeline.findings(&rules.book).unwrap_or_default();
            graph = timeline.graph().unwrap_or(graph);
            let length = timeline.length().max(1);
            let mut named: HashMap<usize, Vec<String>> = HashMap::new();
            found.findings.iter().for_each(|finding| named.entry(finding.step).or_default().push(finding.title.clone()));
            let mut seen: HashSet<(u8, u32)> = HashSet::new();
            timeline.each(&Query::default(), |step, slot, names| {
                let time = slot.time / (PER_SECOND / 1_000_000);
                bars[((time.saturating_mul(BARS as u64) / length) as usize).min(BARS - 1)] += 1;
                let action = slot.action();
                let titles = named.remove(&step);
                let is_telling = slot.is_ok() && matches!(action, Action::StartedProcess | Action::Ended | Action::Connected | Action::CreatedService | Action::CreatedTask | Action::HeldProgram | Action::LoadedDriver) && seen.insert((slot.action, if action == Action::Ended { u32::from(slot.process) } else { slot.target }));
                if (is_telling && events.len() < MOST_ROWS) || titles.is_some() {
                    let text = |place: u32| names.texts.get(place as usize).map(|text| text.to_string()).unwrap_or_default();
                    events.push(Event { time, process: names.about.processes.get(usize::from(slot.process)).map(Participant::label).unwrap_or_default(), action, target: text(slot.target), note: text(slot.note), findings: titles.unwrap_or_default() });
                }
            });
            if events.len() >= MOST_ROWS {
                gaps.push("Only a part of the events is listed".to_owned());
            }
            if timeline.lost() > 0 {
                gaps.push(format!("{} events were lost", timeline.lost()));
            }
        } else {
            gaps.push("There is no timeline".to_owned());
        }
        if let Some(run) = &recording.sandbox {
            gaps.extend(run.gaps.iter().cloned());
        }
        gaps.append(&mut found.gaps);

        // Files it left behind, with their sums.
        let folder = recordings.timeline_folder(id)?.with_file_name("dropped");
        let left: Vec<(String, u64, Option<std::path::PathBuf>)> = if recording.sandbox.is_some() {
            run.dropped.iter().enumerate().map(|(place, file)| (file.path.clone(), file.size, file.is_kept.then(|| folder.join(format!("{place}.bin"))))).collect()
        } else {
            activity.files.iter().filter(|file| (file.is_new || file.written > 0) && !file.is_deleted).map(|file| (file.path.clone(), file.written, Some(Path::new(&file.path).to_owned()).filter(|path| path.is_absolute()))).collect()
        };
        if left.len() > MOST_ROWS {
            gaps.push(format!("Only {MOST_ROWS} of {} files are listed", left.len()));
        }
        let (mut read, mut sums) = (0, 0);
        let files = left.into_iter().take(MOST_ROWS).map(|(path, size, place)| {
            let about = place.as_ref().and_then(|place| fs::metadata(place).ok()).filter(fs::Metadata::is_file);
            let size = about.as_ref().map_or(size, fs::Metadata::len);
            let sha256 = place.filter(|_| about.is_some() && size <= LARGEST && sums < MOST_SUMS && read + size <= MOST_BYTES).and_then(|place| sum(&place).ok());
            if sha256.is_some() {
                (read, sums) = (read + size, sums + 1);
            }
            Left { path, size, sha256 }
        }).collect();

        let mut changes: Vec<Changed> = recordings.changes(id).unwrap_or_default().into_iter().filter(|found| found.owner != residue_core::owner::Owner::Background).map(|found| Changed { path: found.change.value.as_ref().map_or_else(|| found.change.path.clone(), |value| format!(r"{}\{value}", found.change.path)), kind: found.change.kind, what: found.change.what }).collect();
        if changes.len() > MOST_ROWS {
            gaps.push(format!("Only {MOST_ROWS} of {} changes are listed", changes.len()));
            changes.truncate(MOST_ROWS);
        }
        let screens = recordings.timeline_folder(id)?.with_file_name("screens");
        let pictures: Vec<Vec<u8>> = (0..run.shots.len().min(MOST_SHOTS)).map(|place| fs::read(screens.join(format!("{place}.png"))).unwrap_or_default()).collect();
        if run.shots.len() > MOST_SHOTS {
            gaps.push(format!("Only {MOST_SHOTS} of {} screens are shown", run.shots.len()));
        }
        // The person in the sandbox is nobody.
        let profile = std::env::var("USERPROFILE").ok().filter(|profile| profile.len() > 3);
        let clues = crate::clues::families(&found).into_iter().chain(run.clues).collect();
        Ok(Self { made_by: format!("Residue {}", env!("CARGO_PKG_VERSION")), recording, summary, findings: found.findings, graph, events, files, changes, contacts: activity.contacts, requests: run.requests, clues, planted: run.baits, screens: run.shots, gaps, bars, pictures, profile })
    }

    /// Without the name of the person, because reports are for others.
    fn plain(&self, text: &str) -> String {
        const NAME: &str = "%USERPROFILE%";
        let Some(profile) = &self.profile else { return text.to_owned() };
        // Same length in lower case, or else the places would not fit.
        let (lower, wanted) = (text.to_ascii_lowercase(), profile.to_ascii_lowercase());
        let (mut found, mut from) = (String::with_capacity(text.len()), 0);
        for (at, _) in lower.match_indices(&wanted) {
            // "C:\Users\sam" is not a part of "C:\Users\samantha".
            if text[at + wanted.len()..].chars().next().is_none_or(|next| !next.is_alphanumeric()) {
                found.push_str(&text[from..at]);
                found.push_str(NAME);
                from = at + wanted.len();
            }
        }
        found.push_str(&text[from..]);
        found
    }

    fn plain_all(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.plain(text),
            Value::Array(all) => all.iter_mut().for_each(|value| self.plain_all(value)),
            Value::Object(all) => all.values_mut().for_each(|value| self.plain_all(value)),
            _ => {}
        }
    }

    pub fn json(&self) -> io::Result<String> {
        let mut value = serde_json::to_value(self)?;
        self.plain_all(&mut value);
        Ok(serde_json::to_string_pretty(&value)?)
    }

    // ---- STIX

    pub fn stix(&self) -> io::Result<String> {
        let mut bundle = self.bundle();
        self.plain_all(&mut bundle);
        Ok(serde_json::to_string_pretty(&bundle)?)
    }

    fn bundle(&self) -> Value {
        // Things that can be seen always get the same id for the same content.
        const SPACE: Uuid = Uuid::from_u128(0x00abedb4_aa42_466c_9c01_fed23315a9b7);
        let (started, ended) = (self.recording.started, self.recording.started + self.summary.seconds);
        let now = date(store::now());
        let mut all: BTreeMap<String, Value> = BTreeMap::new();
        let mut seen = |kind: &str, by: Value, mut rest: Value| -> String {
            let mut by = by;
            self.plain_all(&mut by);
            let id = format!("{kind}--{}", Uuid::new_v5(&SPACE, by.to_string().as_bytes()));
            rest["type"] = kind.into();
            rest["spec_version"] = "2.1".into();
            rest["id"] = id.clone().into();
            all.entry(id.clone()).or_insert(rest);
            id
        };
        let mut observed: Vec<String> = Vec::new();
        let sample = self.recording.sandbox.as_ref().filter(|run| !run.sha256.is_empty()).map(|run| {
            let name = residue_core::path::name(&run.file);
            seen("file", json!({ "hashes": { "SHA-256": run.sha256 }, "name": name }), json!({ "hashes": { "SHA-256": run.sha256 }, "name": name }))
        });
        for file in &self.files {
            let name = residue_core::path::name(&file.path).to_owned();
            let folder = file.path.rsplit_once('\\').map(|(folder, _)| folder.to_owned()).filter(|folder| !folder.is_empty());
            let folder = folder.map(|folder| seen("directory", json!({ "path": folder }), json!({ "path": folder })));
            let (mut by, mut rest) = (json!({}), json!({ "name": name, "size": file.size }));
            if let Some(sum) = &file.sha256 {
                by["hashes"] = json!({ "SHA-256": sum });
                rest["hashes"] = json!({ "SHA-256": sum });
            }
            by["name"] = name.into();
            if let Some(folder) = folder {
                by["parent_directory_ref"] = folder.clone().into();
                rest["parent_directory_ref"] = folder.into();
            }
            observed.push(seen("file", by, rest));
        }
        let address = |seen: &mut dyn FnMut(&str, Value, Value) -> String, text: &str| match text.parse::<std::net::IpAddr>() {
            Ok(ip) => Some(seen(if ip.is_ipv4() { "ipv4-addr" } else { "ipv6-addr" }, json!({ "value": text }), json!({ "value": text }))),
            Err(_) => None,
        };
        let is_name = |host: &str| !host.is_empty() && host.contains('.') && host.parse::<std::net::IpAddr>().is_err() && host.chars().all(|letter| letter.is_alphanumeric() || ".-_".contains(letter));
        for contact in &self.contacts {
            let Some(to) = address(&mut seen, &contact.address) else { continue };
            let protocol = contact.protocol.to_lowercase();
            observed.push(seen("network-traffic", json!({ "dst_port": contact.port, "dst_ref": to, "protocols": [protocol] }), json!({ "dst_port": contact.port, "dst_ref": to, "protocols": [protocol], "src_byte_count": contact.sent, "dst_byte_count": contact.received })));
            observed.push(to);
            if let Some(host) = contact.host.as_deref().filter(|host| is_name(host)) {
                observed.push(seen("domain-name", json!({ "value": host }), json!({ "value": host })));
            }
        }
        for request in &self.requests {
            if is_name(&request.host) {
                observed.push(seen("domain-name", json!({ "value": request.host }), json!({ "value": request.host })));
            }
            if request.url.contains("://") {
                observed.push(seen("url", json!({ "value": request.url }), json!({ "value": request.url })));
            }
        }
        for change in self.changes.iter().filter(|change| change.kind == Kind::Key) {
            observed.push(seen("windows-registry-key", json!({ "key": change.path }), json!({ "key": change.path })));
        }
        let mut other = |kind: &str, mut rest: Value| -> String {
            // Nothing says that two of these are the same thing.
            let id = format!("{kind}--{}", Uuid::new_v4());
            rest["type"] = kind.into();
            rest["spec_version"] = "2.1".into();
            rest["id"] = id.clone().into();
            if kind != "process" {
                rest["created"] = now.clone().into();
                rest["modified"] = now.clone().into();
            }
            all.insert(id.clone(), rest);
            id
        };
        for node in self.graph.nodes.iter().filter(|node| node.kind == NodeKind::Process) {
            let mut process = json!({ "pid": node.process.unwrap_or(0) });
            if !node.line.is_empty() || !node.path.is_empty() {
                process["command_line"] = if node.line.is_empty() { &node.path } else { &node.line }.clone().into();
            }
            observed.push(other("process", process));
        }
        observed.sort();
        observed.dedup();
        let mut refs = Vec::new();
        if !observed.is_empty() {
            refs.push(other("observed-data", json!({ "first_observed": date(started), "last_observed": date(ended), "number_observed": 1, "object_refs": observed })));
        }
        let mut known = HashSet::new();
        for technique in self.findings.iter().flat_map(|finding| &finding.techniques).filter(|technique| known.insert(technique.id.clone())) {
            let name = if technique.name.is_empty() { &technique.id } else { &technique.name };
            refs.push(other("attack-pattern", json!({ "name": name, "external_references": [{ "source_name": "mitre-attack", "external_id": technique.id, "url": format!("https://attack.mitre.org/techniques/{}/", technique.id.replace('.', "/")) }] })));
        }
        let version = env!("CARGO_PKG_VERSION");
        // Rules can say that something is worth a look, not what it is.
        let mut analysis = json!({ "product": "residue", "version": version, "result": if self.summary.score.unwrap_or(0) >= 4 { "suspicious" } else { "unknown" }, "analysis_started": date(started), "analysis_ended": date(ended) });
        if let Some(sample) = sample {
            analysis["sample_ref"] = sample.into();
        }
        refs.push(other("malware-analysis", analysis));
        let lines: Vec<String> = self.findings.iter().map(|finding| format!("{}: {}", name_of(finding.level), finding.title)).collect();
        let mut report = json!({ "name": self.recording.name, "report_types": ["observed-data"], "published": now, "object_refs": refs, "description": if lines.is_empty() { "No findings".to_owned() } else { lines.join("\n") } });
        if !self.recording.tags.is_empty() {
            report["labels"] = json!(self.recording.tags);
        }
        other("report", report);
        json!({ "type": "bundle", "id": format!("bundle--{}", Uuid::new_v4()), "objects": all.into_values().collect::<Vec<_>>() })
    }

    // ---- the page

    /// One file with everything in it. It asks for nothing and runs nothing, and all text in it is only text.
    pub fn html(&self) -> String {
        let safe = |text: &str| escape(&self.plain(text));
        let (recording, summary) = (&self.recording, &self.summary);
        let mut page = String::with_capacity(1 << 20);
        let name = safe(if recording.name.is_empty() { "Unnamed" } else { &recording.name });
        let _ = write!(page, "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; img-src data:\"><meta name=\"viewport\" content=\"width=device-width\"><title>{name}</title><style>{STYLE}</style></head><body><main><header><h1>{name}</h1><p>{}", date(recording.started).replace('T', " ").trim_end_matches(".000Z"));
        page.push_str(" UTC");
        if let Some(run) = &recording.sandbox {
            let _ = write!(page, " · {} · Network {} · {}", safe(&run.machine), safe(&run.network.to_lowercase()), safe(&run.ended));
        }
        page.push_str("</p>");
        recording.tags.iter().for_each(|tag| { let _ = write!(page, "<span class=\"tag\">{}</span>", safe(tag)); });
        if !recording.note.is_empty() {
            let _ = write!(page, "<p class=\"note\">{}</p>", safe(&recording.note));
        }
        page.push_str("</header><dl>");
        let figures = [
            (summary.score.map_or("–".to_owned(), |score| format!("{score} / 10")), "risk"), (summary.findings.to_string(), "findings"), (summary.processes.to_string(), "processes"), (thousands(summary.steps as u64), "steps"),
            (self.files.len().to_string(), "files"), (self.contacts.iter().map(|contact| contact.host.as_deref().unwrap_or(&contact.address)).collect::<HashSet<_>>().len().to_string(), "hosts"), (clock(summary.seconds * 1_000_000), "duration"),
        ];
        figures.iter().for_each(|(value, text)| { let _ = write!(page, "<div><dd>{value}</dd><dt>{text}</dt></div>"); });
        page.push_str("</dl>");
        if let Some(run) = &recording.sandbox {
            let _ = write!(page, "<p class=\"mono\">{}<br>SHA-256 {}</p>", safe(&run.file), safe(&run.sha256));
        }
        if !self.gaps.is_empty() {
            let _ = write!(page, "<details class=\"gaps\"><summary>{} incomplete</summary><ul>{}</ul></details>", self.gaps.len(), self.gaps.iter().map(|gap| format!("<li>{}</li>", safe(gap))).collect::<String>());
        }

        let who = |all: &[String]| all.iter().map(|one| safe(one)).collect::<Vec<_>>().join("<br>");
        table(&mut page, "Findings", &["Level", "Finding", "ATT&amp;CK", "Process", "Target", "First"], self.findings.iter().map(|finding| {
            let techniques = finding.techniques.iter().map(|technique| safe(&format!("{} {}", technique.id, technique.name))).collect::<Vec<_>>().join("<br>");
            [level(finding.level), format!("<b>{}</b><br><span>{}</span>", safe(&finding.title), safe(&finding.description)), techniques, who(&finding.processes), format!("<span class=\"mono\">{}</span>", who(&finding.targets)), clock(finding.first)]
        }), true);
        if !self.graph.nodes.is_empty() {
            page.push_str("<h2>Processes</h2>");
            page.push_str(&self.picture_of_processes());
        }
        if self.bars.iter().any(|count| *count > 0) {
            page.push_str("<h2>Timeline</h2>");
            page.push_str(&self.picture_of_time());
        }
        table(&mut page, "Events", &["Time", "Process", "Action", "Target", "Finding"], self.events.iter().map(|event| {
            let note = if event.note.is_empty() || event.note == event.target { String::new() } else { format!("<br><span>{}</span>", safe(&event.note)) };
            [clock(event.time), safe(&event.process), words(&name_of(event.action)), format!("<span class=\"mono\">{}{note}</span>", safe(&event.target)), event.findings.iter().map(|title| safe(title)).collect::<Vec<_>>().join("<br>")]
        }), self.events.len() <= 40);
        table(&mut page, "Files", &["File", "Size", "SHA-256"], self.files.iter().map(|file| [format!("<span class=\"mono\">{}</span>", safe(&file.path)), bytes(file.size), format!("<span class=\"mono\">{}</span>", file.sha256.as_deref().unwrap_or("–"))]), self.files.len() <= 40);
        table(&mut page, "Network", &["Host", "Address", "Sent", "Received"], self.contacts.iter().map(|contact| [safe(contact.host.as_deref().unwrap_or("")), format!("<span class=\"mono\">{}:{} {}</span>", safe(&contact.address), contact.port, safe(&contact.protocol)), bytes(contact.sent), bytes(contact.received)]), self.contacts.len() <= 40);
        table(&mut page, "Extracted", &["Kind", "Value", "From"], self.clues.iter().take(MOST_ROWS).map(|clue| [safe(&name_of(clue.kind)), format!("<span class=\"mono\">{}</span> {}", safe(&clue.value), safe(&clue.note)), safe(&clue.from.join(", "))]), true);
        table(&mut page, "Planted files", &["Path", "What happened", "By"], self.planted.iter().take(MOST_ROWS).map(|file| [format!("<span class=\"mono\">{}</span>", safe(&file.path)), safe(&if file.acts.is_empty() { "untouched".to_owned() } else { file.acts.join(", ") }), safe(&file.by.join(", "))]), self.planted.len() <= 40);
        table(&mut page, "Requests", &["Time", "Protocol", "Request", "Status"], self.requests.iter().take(MOST_ROWS).map(|request| [clock(request.time), name_of(request.protocol).to_uppercase(), format!("<span class=\"mono\">{} {}</span>", safe(&request.method), safe(if request.url.is_empty() { &request.host } else { &request.url })), request.status.map_or_else(|| safe(&request.note), |status| status.to_string())]), self.requests.len() <= 40);
        table(&mut page, "Changes", &["", "Kind", "Path"], self.changes.iter().map(|change| [match change.what { What::Added => "New", What::Changed => "Changed", What::Removed => "Deleted" }.to_owned(), words(&name_of(change.kind)), format!("<span class=\"mono\">{}</span>", safe(&change.path))]), self.changes.len() <= 40);
        if self.pictures.iter().any(|picture| !picture.is_empty()) {
            page.push_str("<h2>Screens</h2><div class=\"screens\">");
            for (shot, picture) in self.screens.iter().zip(&self.pictures).filter(|(_, picture)| !picture.is_empty()) {
                let text = format!("{}{}", clock(shot.time), shot.pressed.as_ref().map(|button| format!(", pressed {}", safe(button))).unwrap_or_default());
                let _ = write!(page, "<figure><img alt=\"Screen at {text}\" src=\"data:image/png;base64,{}\"><figcaption>{text}</figcaption></figure>", base64::engine::general_purpose::STANDARD.encode(picture));
            }
            page.push_str("</div>");
        }
        let _ = write!(page, "<footer>{}</footer></main></body></html>", self.made_by);
        page
    }

    /// A tree from left to right. Everything that is not a start is a dashed line.
    fn picture_of_processes(&self) -> String {
        const MOST: usize = 120;
        const WIDE: usize = 210;
        const HIGH: usize = 40;
        let nodes: Vec<&Node> = self.graph.nodes.iter().collect();
        let place: HashMap<&str, usize> = nodes.iter().enumerate().map(|(place, node)| (node.id.as_str(), place)).collect();
        let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        let mut has_parent = vec![false; nodes.len()];
        for edge in self.graph.edges.iter().filter(|edge| matches!(edge.kind, EdgeKind::Started | EdgeKind::Handed)) {
            if let (Some(from), Some(to)) = (place.get(edge.from.as_str()), place.get(edge.to.as_str())) && from != to && !has_parent[*to] {
                has_parent[*to] = true;
                children[*from].push(*to);
            }
        }
        let mut spots: HashMap<usize, (usize, usize)> = HashMap::new();
        let mut order = Vec::new();
        // Those without a parent first. The rest is only in circles.
        let mut waiting: Vec<(usize, usize)> = (0..nodes.len()).filter(|node| has_parent[*node]).chain((0..nodes.len()).filter(|node| !has_parent[*node])).map(|node| (node, 0)).rev().collect();
        waiting.sort_by_key(|(node, _)| (!has_parent[*node], std::cmp::Reverse(*node)));
        while let Some((node, depth)) = waiting.pop() {
            if order.len() >= MOST {
                break;
            }
            if spots.contains_key(&node) {
                continue;
            }
            spots.insert(node, (depth, order.len()));
            order.push(node);
            children[node].iter().rev().for_each(|child| waiting.push((*child, depth + 1)));
        }
        let middle = |(depth, row): (usize, usize)| (depth * WIDE + 10, row * HIGH + 24);
        let width = spots.values().map(|(depth, _)| depth).max().unwrap_or(&0) * WIDE + 200;
        let mut picture = format!("<div class=\"wide\"><svg role=\"img\" aria-label=\"Processes\" width=\"{width}\" height=\"{}\">", order.len() * HIGH + 8);
        let started: HashSet<(usize, usize)> = children.iter().enumerate().flat_map(|(from, all)| all.iter().map(move |to| (from, *to))).collect();
        for edge in &self.graph.edges {
            let (Some(from), Some(to)) = (place.get(edge.from.as_str()), place.get(edge.to.as_str())) else { continue };
            let (Some(a), Some(b)) = (spots.get(from).copied(), spots.get(to).copied()) else { continue };
            let ((ax, ay), (bx, by)) = (middle(a), middle(b));
            let title = self.about(edge);
            if edge.kind == EdgeKind::Started && started.contains(&(*from, *to)) {
                let _ = write!(picture, "<path d=\"M{} {}V{by}H{bx}\"><title>{title}</title></path>", ax + 12, ay + 14);
            } else {
                let (x1, x2) = (ax + 180, bx + 180);
                let _ = write!(picture, "<path class=\"{}\" d=\"M{x1} {ay}C{} {ay} {} {by} {x2} {by}\"><title>{title}</title></path>", if edge.kind == EdgeKind::Injected { "bad" } else { "dash" }, x1.max(x2) + 30, x1.max(x2) + 30);
            }
        }
        for node in &order {
            let ((x, y), node) = (middle(spots[node]), nodes[*node]);
            let text: String = self.plain(&node.name).chars().take(22).collect();
            let _ = write!(picture, "<g><title>{}</title><rect x=\"{x}\" y=\"{}\" width=\"180\" height=\"28\" rx=\"5\"/><text x=\"{}\" y=\"{}\">{}</text>{}</g>", escape(&self.plain(if node.line.is_empty() { &node.path } else { &node.line })), y - 14, x + 9, y + 4, escape(&text), node.process.map(|number| format!("<text class=\"number\" x=\"{}\" y=\"{}\">{number}</text>", x + 172, y + 4)).unwrap_or_default());
        }
        picture.push_str("</svg></div>");
        let missing = nodes.len() - order.len() + self.graph.left_out;
        if missing > 0 {
            let _ = write!(picture, "<p>{missing} more</p>");
        }
        picture
    }

    fn about(&self, edge: &Edge) -> String {
        escape(&self.plain(&format!("{} {}x\n{}", words(&name_of(edge.kind)), edge.count, edge.examples.join("\n"))))
    }

    /// How busy it was, with a mark for each finding.
    fn picture_of_time(&self) -> String {
        let most = self.bars.iter().copied().max().unwrap_or(1).max(1) as f64;
        let length = (self.summary.seconds * 1_000_000).max(self.events.iter().map(|event| event.time).max().unwrap_or(0)).max(1);
        let mut picture = format!("<svg role=\"img\" aria-label=\"Steps over time\" class=\"time\" viewBox=\"0 0 {} 100\" preserveAspectRatio=\"none\">", BARS * 8);
        for (place, count) in self.bars.iter().enumerate().filter(|(_, count)| **count > 0) {
            // The root shows quiet times next to very busy ones.
            let height = ((*count as f64 / most).sqrt() * 80.0).max(2.0);
            let _ = write!(picture, "<rect x=\"{}\" y=\"{:.1}\" width=\"6\" height=\"{height:.1}\"><title>{} steps</title></rect>", place * 8 + 1, 100.0 - height, thousands(*count as u64));
        }
        for finding in &self.findings {
            let x = finding.first as f64 / length as f64 * (BARS * 8) as f64;
            let _ = write!(picture, "<path class=\"{}\" d=\"M{x:.1} 0v14\"><title>{} {}</title></path>", if finding.level >= Level::High { "bad" } else { "mark" }, clock(finding.first), escape(&finding.title));
        }
        let _ = write!(picture, "</svg><p class=\"ends\"><span>0:00</span><span>{}</span></p>", clock(length));
        picture
    }
}

fn table<const N: usize>(page: &mut String, title: &str, head: &[&str; N], rows: impl Iterator<Item = [String; N]>, is_open: bool) {
    let mut rows = rows.peekable();
    if rows.peek().is_none() {
        return;
    }
    let mut count = 0;
    let body: String = rows.map(|row| { count += 1; format!("<tr>{}</tr>", row.iter().map(|cell| format!("<td>{cell}</td>")).collect::<String>()) }).collect();
    let _ = write!(page, "<details{}><summary><h2>{title} <small>{}</small></h2></summary><div class=\"wide\"><table><thead><tr>{}</tr></thead><tbody>{body}</tbody></table></div></details>", if is_open { " open" } else { "" }, thousands(count), head.iter().map(|name| format!("<th>{name}</th>")).collect::<String>());
}

/// So that no text can become a part of the page.
fn escape(text: &str) -> String {
    let mut found = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => found.push_str("&amp;"),
            '<' => found.push_str("&lt;"),
            '>' => found.push_str("&gt;"),
            '"' => found.push_str("&quot;"),
            '\'' => found.push_str("&#39;"),
            // These could turn the direction of everything after them.
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => found.push('\u{fffd}'),
            letter if letter.is_control() && letter != '\n' => found.push(' '),
            letter => found.push(letter),
        }
    }
    found
}

/// "wroteFile" becomes "Wrote file".
fn words(name: &str) -> String {
    let mut found = String::new();
    for (place, letter) in name.chars().enumerate() {
        if place == 0 {
            found.extend(letter.to_uppercase());
        } else if letter.is_uppercase() {
            found.push(' ');
            found.extend(letter.to_lowercase());
        } else {
            found.push(letter);
        }
    }
    found
}

fn level(level: Level) -> String {
    let name = name_of(level);
    format!("<span class=\"level {name}\">{}</span>", words(&name))
}

fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut found = String::new();
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            found.push(',');
        }
        found.push(digit);
    }
    found
}

fn bytes(number: u64) -> String {
    let (mut value, mut unit) = (number as f64, 0);
    while value >= 1000.0 && unit < 4 {
        value /= 1000.0;
        unit += 1;
    }
    let name = ["B", "KB", "MB", "GB", "TB"][unit];
    if unit == 0 || value >= 100.0 { format!("{value:.0} {name}") } else { format!("{value:.1} {name}") }
}

/// Microseconds as "1:02.345".
fn clock(time: u64) -> String {
    format!("{}:{:02}.{:03}", time / 60_000_000, time / 1_000_000 % 60, time / 1000 % 1000)
}

/// Seconds since 1970 as "2026-12-30T01:02:03.000Z".
fn date(seconds: u64) -> String {
    let (days, rest) = ((seconds / 86_400) as i64, seconds % 86_400);
    // Years that begin in March have their extra day at the end.
    let shifted = days + 719_468;
    let (era, day) = (shifted.div_euclid(146_097), shifted.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let in_year = day - (365 * year + year / 4 - year / 100);
    let month = (5 * in_year + 2) / 153;
    let (day, month) = (in_year - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let year = year + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", rest / 3600, rest / 60 % 60, rest % 60)
}

const STYLE: &str = "\
:root{color-scheme:dark;--bg:#2b2d31;--line:#44474e;--text:#fff;--quiet:#b9bcc4;--bad:#f0a35e;--box:#34373c}\
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:14px/1.5 'Segoe UI',system-ui,sans-serif}\
main{max-width:1200px;margin:auto;padding:32px 24px}h1{font-size:24px;margin:0;overflow-wrap:anywhere}h2{display:inline-block;font-size:17px;margin:28px 0 10px}h2 small,p,td span,footer,dt{color:var(--quiet);font-weight:400}\
.note{white-space:pre-wrap;color:var(--text)}.tag{display:inline-block;border:1px solid var(--line);border-radius:4px;padding:1px 8px;margin-right:6px;font-size:12px}\
dl{display:flex;flex-wrap:wrap;gap:12px 36px;margin:24px 0}dd{margin:0;font-size:19px;font-weight:600}dt{font-size:12px}\
summary{cursor:pointer}.wide{overflow-x:auto}table{border-collapse:collapse;width:100%}th,td{border-bottom:1px solid var(--line);padding:6px 14px 6px 0;text-align:left;vertical-align:top;overflow-wrap:anywhere;min-width:64px}th{color:var(--quiet);font-weight:600;font-size:12px}\
.mono,td .mono{font-family:Consolas,monospace;font-size:12px;overflow-wrap:anywhere;color:var(--text)}.mono span{color:var(--quiet)}\
.level{white-space:nowrap}td .level.high,td .level.critical{color:var(--bad);font-weight:600}td .level.medium{color:var(--text);font-weight:600}\
svg{display:block}svg path{fill:none;stroke:var(--quiet);stroke-width:1.25}svg path.dash{stroke-dasharray:4 4}svg path.bad{stroke:var(--bad);stroke-width:2}svg path.mark{stroke:var(--text);stroke-width:2}\
svg rect{fill:var(--box);stroke:var(--line)}svg text{fill:var(--text);font-size:12px}svg .number{fill:var(--quiet);text-anchor:end}.time{width:100%;height:110px}.time rect{fill:var(--quiet);stroke:none}.ends{display:flex;justify-content:space-between;font-size:12px;margin:4px 0}\
.screens{display:grid;grid-template-columns:repeat(auto-fill,minmax(340px,1fr));gap:16px}figure{margin:0}img{width:100%;border:1px solid var(--line);border-radius:5px}figcaption{font-size:12px;color:var(--quiet)}footer{margin-top:40px;font-size:12px}\
@media print{:root{color-scheme:light;--bg:#fff;--line:#ccc;--text:#000;--quiet:#555;--bad:#a34a00;--box:#f3f3f3}main{padding:0}}";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right() {
        for (seconds, wanted) in [(0, "1970-01-01T00:00:00.000Z"), (951_782_399, "2000-02-28T23:59:59.000Z"), (951_782_400, "2000-02-29T00:00:00.000Z"), (1_798_675_200, "2026-12-31T00:00:00.000Z"), (4_107_542_400, "2100-03-01T00:00:00.000Z")] {
            assert_eq!(date(seconds), wanted);
        }
    }

    #[test]
    fn text_stays_text() {
        assert_eq!(escape("<img src=x onerror='a'>\u{202e}\u{7}&"), "&lt;img src=x onerror=&#39;a&#39;&gt;\u{fffd} &amp;");
        assert_eq!((words("wroteFile").as_str(), thousands(1_234_567).as_str(), thousands(12).as_str(), bytes(1_550).as_str(), clock(62_345_000).as_str()), ("Wrote file", "1,234,567", "12", "1.6 KB", "1:02.345"));
    }
}
