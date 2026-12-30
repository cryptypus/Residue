//! What the network of the machine allows, how fast it is, and who answers in the place of others.

use std::{net::{Ipv4Addr, SocketAddrV4}, ops::RangeInclusive, sync::atomic::{AtomicBool, Ordering::Relaxed}, time::Instant};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How the simulated internet answers those who have no server of their own.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Answers {
    /// Every page is there. Programs are not.
    #[default]
    Found,
    /// Every page says 404.
    NotFound,
    /// No name exists.
    NoNames,
}

/// Answers in the place of somebody else.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Server {
    /// "example.com", "*.example.com", "1.2.3.4:8080" or "*:4444".
    pub address: String,
    /// "/news", "/files/*", or nothing for every path.
    pub path: String,
    /// 0 sends the text to everybody who connects, without any HTTP.
    pub status: u16,
    /// "text/html"
    pub kind: String,
    pub text: String,
    /// A file of this PC instead of the text.
    pub file: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Traffic {
    /// Kilobits in a second, in each direction. 0 is as fast as it goes.
    pub speed: u32,
    /// Milliseconds.
    pub delay: u32,
    /// Percent of the packets.
    pub loss: u32,
    /// "example.com", "10.0.0.0/8", "1.2.3.4-1.2.3.9", ":25", "example.com:443", "udp" or "smtp".
    pub block: Vec<String>,
    /// The list is what may be reached, and everything else is not.
    pub only: bool,
    pub answers: Answers,
    pub servers: Vec<Server>,
    /// SOCKS5, as "name:password@1.2.3.4:1080". Only for the real internet.
    pub proxy: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    Tcp,
    Udp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Whom {
    Everybody,
    /// Also everything below it.
    Name(String),
    Addresses(RangeInclusive<u32>),
}

/// Somebody on the network, as it is written in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    whom: Whom,
    ports: Vec<RangeInclusive<u16>>,
    way: Option<Way>,
}

const PROTOCOLS: [(&str, &[u16]); 13] = [
    ("http", &[80, 8000, 8080]), ("https", &[443, 8443]), ("smtp", &[25, 465, 587]), ("ftp", &[20, 21]), ("dns", &[53, 853]), ("ssh", &[22]), ("telnet", &[23]),
    ("smb", &[139, 445]), ("rdp", &[3389]), ("irc", &[6660, 6667, 6697]), ("pop3", &[110, 995]), ("imap", &[143, 993]), ("tor", &[9001, 9030, 9050, 9051, 9150]),
];

fn ports(text: &str) -> Option<RangeInclusive<u16>> {
    let (first, last) = text.split_once('-').unwrap_or((text, text));
    let (first, last) = (first.parse().ok()?, last.parse().ok()?);
    (first > 0 && first <= last).then_some(first..=last)
}

fn addresses(text: &str) -> Option<RangeInclusive<u32>> {
    let address = |text: &str| text.trim().parse::<Ipv4Addr>().ok().map(u32::from);
    if let Some((base, size)) = text.split_once('/') {
        let (base, size) = (address(base)?, size.parse::<u32>().ok().filter(|size| *size <= 32)?);
        let rest = u32::MAX.checked_shr(size).unwrap_or(0);
        return Some(base & !rest..=base | rest);
    }
    if let Some((first, last)) = text.split_once('-') {
        let (first, last) = (address(first)?, address(last)?);
        return (first <= last).then_some(first..=last);
    }
    address(text).map(|one| one..=one)
}

impl Target {
    fn read(text: &str) -> Result<Self, String> {
        let wrong = || format!("“{}” is no name, address, port or protocol", text.trim());
        let lower = text.trim().to_lowercase();
        // Somebody may paste a whole address.
        let (scheme, rest) = lower.split_once("://").map_or((None, lower.as_str()), |(scheme, rest)| (Some(scheme), rest.split(['/', '?', '#']).next().unwrap_or(rest)));
        let everybody = |ports: Vec<RangeInclusive<u16>>, way| Self { whom: Whom::Everybody, ports, way };
        let known = |name: &str| PROTOCOLS.iter().find(|(known, _)| *known == name).map(|(_, ports)| ports.iter().map(|port| *port..=*port).collect::<Vec<_>>());
        if scheme.is_none() {
            match rest {
                "" => return Err("There is nothing on the line".into()),
                "*" => return Ok(everybody(vec![], None)),
                "tcp" => return Ok(everybody(vec![], Some(Way::Tcp))),
                "udp" => return Ok(everybody(vec![], Some(Way::Udp))),
                _ => {}
            }
            if let Some(ports) = known(rest) {
                return Ok(everybody(ports, None));
            }
        }
        let (whom, port) = rest.rsplit_once(':').map_or((rest, None), |(whom, port)| (whom, Some(port)));
        let mut own = match port {
            Some(port) => vec![ports(port).ok_or_else(wrong)?],
            None => vec![],
        };
        let way = match whom { "tcp" => Some(Way::Tcp), "udp" => Some(Way::Udp), _ => None };
        if way.is_some() {
            return Ok(everybody(own, way));
        }
        if own.is_empty() && let Some(scheme) = scheme {
            own = known(scheme).ok_or_else(wrong)?;
        }
        if whom.is_empty() || whom == "*" {
            return Ok(everybody(own, None));
        }
        if let Some(range) = addresses(whom) {
            return Ok(Self { whom: Whom::Addresses(range), ports: own, way: None });
        }
        let name = whom.trim_start_matches("*.").trim_end_matches('.');
        let is_name = name.contains(|letter: char| letter.is_alphabetic()) && !name.contains("..") && !name.starts_with('.') && name.chars().all(|letter| letter.is_alphanumeric() || matches!(letter, '.' | '-' | '_'));
        if is_name { Ok(Self { whom: Whom::Name(name.to_owned()), ports: own, way: None }) } else { Err(wrong()) }
    }

    fn has_name(&self, name: &str) -> bool {
        match &self.whom {
            Whom::Everybody => true,
            Whom::Name(own) => name.trim_end_matches('.').to_lowercase().strip_suffix(own.as_str()).is_some_and(|before| before.is_empty() || before.ends_with('.')),
            Whom::Addresses(_) => false,
        }
    }

    fn fits(&self, name: Option<&str>, to: SocketAddrV4, way: Way) -> bool {
        let is_him = match &self.whom {
            Whom::Addresses(range) => range.contains(&u32::from(*to.ip())),
            Whom::Everybody => true,
            Whom::Name(_) => name.is_some_and(|name| self.has_name(name)),
        };
        is_him && self.way.is_none_or(|own| own == way) && (self.ports.is_empty() || self.ports.iter().any(|ports| ports.contains(&to.port())))
    }
}

/// A text that only exists in planted files. Whoever sends it has read one of them.
struct Mark {
    text: String,
    is_sent: AtomicBool,
}

pub(crate) struct Page<'a> {
    pub(crate) status: u16,
    pub(crate) kind: &'a str,
    pub(crate) bytes: &'a [u8],
}

/// `Traffic`, understood.
#[derive(Default)]
pub struct Policy {
    pub(crate) traffic: Traffic,
    targets: Vec<Target>,
    servers: Vec<(Target, Vec<u8>)>,
    marks: Vec<Mark>,
}

/// SOCKS5.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Proxy {
    pub(crate) address: SocketAddrV4,
    pub(crate) login: Option<(String, String)>,
}

impl Proxy {
    fn read(text: &str) -> Result<Option<Self>, String> {
        let text = text.trim().trim_start_matches("socks5://");
        if text.is_empty() {
            return Ok(None);
        }
        let (login, address) = text.rsplit_once('@').map_or((None, text), |(login, address)| (Some(login), address));
        let address = address.parse().map_err(|_| "A proxy is written as 1.2.3.4:1080".to_owned())?;
        let login = login.map(|login| login.split_once(':').unwrap_or((login, ""))).map(|(name, password)| (name.to_owned(), password.to_owned()));
        if login.as_ref().is_some_and(|(name, password)| name.is_empty() || name.len() > 255 || password.len() > 255) {
            return Err("The name for the proxy is missing or too long".into());
        }
        Ok(Some(Self { address, login }))
    }
}

impl Policy {
    /// `bodies`: what the files of the servers hold, in the same order. `marks`: texts of the planted files.
    pub fn new(traffic: &Traffic, bodies: &[Option<Vec<u8>>], marks: Vec<String>) -> Result<Self, String> {
        if traffic.loss > 90 || traffic.delay > 10_000 {
            return Err("At most 90 % of the packets can be lost, and at most 10 seconds waited".into());
        }
        Proxy::read(&traffic.proxy)?;
        let targets = traffic.block.iter().filter(|line| !line.trim().is_empty()).map(|line| Target::read(line)).collect::<Result<_, _>>()?;
        let servers = traffic.servers.iter().enumerate().map(|(place, server)| {
            if server.status != 0 && !(100..=599).contains(&server.status) {
                return Err(format!("{} is no status", server.status));
            }
            if server.kind.chars().any(char::is_control) {
                return Err("A type has one line".into());
            }
            let body = bodies.get(place).cloned().flatten().unwrap_or_else(|| server.text.clone().into_bytes());
            Ok((Target::read(&server.address)?, body))
        }).collect::<Result<_, String>>()?;
        Ok(Self { traffic: traffic.clone(), targets, servers, marks: marks.into_iter().filter(|text| text.len() >= 8).map(|text| Mark { text, is_sent: AtomicBool::new(false) }).collect() })
    }

    /// Names that are asked for over a connection come back at any time.
    pub(crate) fn traffic_waits(&self) -> bool {
        !self.traffic.proxy.trim().is_empty()
    }

    pub(crate) fn proxy(&self) -> Option<Proxy> {
        Proxy::read(&self.traffic.proxy).ok().flatten()
    }

    pub(crate) fn is_blocked(&self, name: Option<&str>, to: SocketAddrV4, way: Way) -> bool {
        self.targets.iter().any(|target| target.fits(name, to, way)) != self.traffic.only
    }

    /// Whether a name may be asked for.
    pub(crate) fn is_unknown(&self, name: &str, to: SocketAddrV4) -> bool {
        if self.traffic.only {
            // An address in the list may have any name.
            return !self.targets.iter().any(|target| target.has_name(name) || matches!(target.whom, Whom::Addresses(_)));
        }
        self.targets.iter().any(|target| target.whom != Whom::Everybody && target.ports.is_empty() && target.has_name(name)) || self.targets.iter().any(|target| target.whom == Whom::Everybody && target.fits(None, to, Way::Udp))
    }

    /// A server that answers there for somebody else.
    pub(crate) fn is_served(&self, name: Option<&str>, to: SocketAddrV4) -> bool {
        self.servers.iter().any(|(target, _)| target.fits(name, to, Way::Tcp))
    }

    pub(crate) fn is_name_served(&self, name: &str) -> bool {
        self.servers.iter().any(|(target, _)| matches!(target.whom, Whom::Name(_)) && target.has_name(name))
    }

    /// What is said to everybody who connects.
    pub(crate) fn greeting(&self, name: Option<&str>, to: SocketAddrV4) -> Option<&[u8]> {
        self.servers.iter().zip(&self.traffic.servers).find(|((target, _), server)| server.status == 0 && target.fits(name, to, Way::Tcp)).map(|((_, body), _)| body.as_slice())
    }

    pub(crate) fn page(&self, name: &str, to: SocketAddrV4, path: &str) -> Option<Page<'_>> {
        let path = path.split_once("://").and_then(|(_, rest)| rest.find('/').map(|at| &rest[at..])).unwrap_or(path);
        let path = path.split(['?', '#']).next().unwrap_or_default();
        self.servers.iter().zip(&self.traffic.servers).find(|((target, _), server)| {
            let own = server.path.trim();
            let has_path = own.is_empty() || own.strip_suffix('*').map_or(own == path, |start| path.starts_with(start));
            server.status != 0 && has_path && target.fits(Some(name), to, Way::Tcp)
        }).map(|((_, body), server)| Page { status: server.status, kind: if server.kind.is_empty() { "text/plain" } else { &server.kind }, bytes: body })
    }

    /// The planted texts that were sent.
    pub(crate) fn sent(&self) -> Vec<String> {
        self.marks.iter().filter(|mark| mark.is_sent.load(Relaxed)).map(|mark| mark.text.clone()).collect()
    }
}

/// Looks for planted texts in what goes out. They may lie across two pieces.
#[derive(Default)]
pub(crate) struct Nose(Vec<u8>);

impl Nose {
    pub(crate) fn smell(&mut self, policy: &Policy, bytes: &[u8]) {
        if policy.marks.is_empty() {
            return;
        }
        let longest = policy.marks.iter().map(|mark| mark.text.len()).max().unwrap_or(0);
        self.0.extend_from_slice(bytes);
        for mark in policy.marks.iter().filter(|mark| !mark.is_sent.load(Relaxed)) {
            if memchr::memmem::find(&self.0, mark.text.as_bytes()).is_some() {
                mark.is_sent.store(true, Relaxed);
            }
        }
        self.0.drain(..self.0.len().saturating_sub(longest - 1));
    }
}

/// How many bytes may still go through now.
pub(crate) struct Meter {
    /// In a second. 0 is no limit.
    rate: f64,
    left: f64,
    last: Instant,
}

impl Meter {
    pub(crate) fn new(kilobits: u32) -> Self {
        Self { rate: f64::from(kilobits) * 125.0, left: 0.0, last: Instant::now() }
    }

    pub(crate) fn room(&mut self) -> usize {
        if self.rate == 0.0 {
            return usize::MAX;
        }
        let (now, most) = (Instant::now(), (self.rate / 10.0).max(1500.0));
        self.left = (self.left + now.duration_since(self.last).as_secs_f64() * self.rate).min(most);
        self.last = now;
        self.left.max(0.0) as usize
    }

    pub(crate) fn spend(&mut self, bytes: usize) {
        self.left -= bytes as f64;
    }
}

/// Loses some packets. It does not have to be good chance, only different each time.
pub(crate) struct Dice {
    percent: u64,
    state: u64,
}

impl Dice {
    pub(crate) fn new(percent: u32) -> Self {
        Self { percent: percent.into(), state: 0x9e37_79b9_7f4a_7c15 }
    }

    pub(crate) fn is_lost(&mut self) -> bool {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 7;
        self.state ^= self.state << 17;
        self.percent > 0 && (self.state >> 32) % 100 < self.percent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn policy(block: &[&str], only: bool) -> Policy {
        Policy::new(&Traffic { block: block.iter().map(ToString::to_string).collect(), only, ..Traffic::default() }, &[], vec![]).unwrap()
    }

    #[test]
    fn every_way_to_write_a_target_works() {
        let blocks = |line: &str, name: Option<&str>, to: &str, way| policy(&[line], false).is_blocked(name, to.parse().unwrap(), way);
        for (line, name, to, way, expected) in [
            ("fern.example", Some("fern.example"), "1.2.3.4:80", Way::Tcp, true), ("*.fern.example", Some("cdn.FERN.example"), "1.2.3.4:80", Way::Tcp, true), ("fern.example", Some("notfern.example"), "1.2.3.4:80", Way::Tcp, false),
            ("https://fern.example/a/b?c", Some("fern.example"), "1.2.3.4:443", Way::Tcp, true), ("https://fern.example/a", Some("fern.example"), "1.2.3.4:80", Way::Tcp, false),
            ("1.2.3.0/24", None, "1.2.3.99:9", Way::Udp, true), ("1.2.3.0/24", None, "1.2.4.0:9", Way::Udp, false), ("0.0.0.0/0", None, "9.9.9.9:1", Way::Tcp, true), ("1.2.3.4-1.2.3.9", None, "1.2.3.9:1", Way::Tcp, true), ("1.2.3.4", None, "1.2.3.5:1", Way::Tcp, false),
            (":25", None, "1.2.3.4:25", Way::Tcp, true), (":25", None, "1.2.3.4:26", Way::Tcp, false), (":6000-7000", None, "1.2.3.4:6667", Way::Tcp, true), ("udp", None, "1.2.3.4:26", Way::Udp, true), ("udp", None, "1.2.3.4:26", Way::Tcp, false),
            ("tcp:4444", None, "1.2.3.4:4444", Way::Tcp, true), ("tcp:4444", None, "1.2.3.4:4444", Way::Udp, false), ("SMTP", None, "1.2.3.4:587", Way::Tcp, true), ("fern.example:443", Some("fern.example"), "1.2.3.4:80", Way::Tcp, false), ("*", None, "1.2.3.4:80", Way::Tcp, true),
        ] {
            assert_eq!(blocks(line, name, to, way), expected, "{line} {name:?} {to} {way:?}");
        }
        for wrong in ["fern example", "1.2.3.4/33", "fern.example:99999", ":0", "a..b", "ftps://x.example", "9.9.9.9-1.1.1.1", "300.1.1.1"] {
            assert!(Policy::new(&Traffic { block: vec![wrong.into()], ..Traffic::default() }, &[], vec![]).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_list_can_also_be_all_there_is() {
        let only = policy(&["fern.example:443"], true);
        assert!(!only.is_blocked(Some("fern.example"), "1.2.3.4:443".parse().unwrap(), Way::Tcp) && only.is_blocked(Some("fern.example"), "1.2.3.4:80".parse().unwrap(), Way::Tcp) && only.is_blocked(None, "1.2.3.4:443".parse().unwrap(), Way::Tcp));
        let dns = "8.8.8.8:53".parse().unwrap();
        assert!(!only.is_unknown("fern.example", dns) && only.is_unknown("other.example", dns));
        // A blocked port leaves the name alone.
        let port = policy(&["fern.example:80", "pine.example"], false);
        assert!(!port.is_unknown("fern.example", dns) && port.is_unknown("a.pine.example", dns) && !policy(&["http"], false).is_unknown("x.example", dns) && policy(&["dns"], false).is_unknown("x.example", dns));
    }

    #[test]
    fn planted_texts_are_found_across_pieces() {
        let policy = Policy::new(&Traffic::default(), &[], vec!["a1b2c3d4e5f6a7b8".into(), "0000111122223333".into()]).unwrap();
        let mut nose = Nose::default();
        nose.smell(&policy, b"file=....a1b2c3d4");
        assert!(policy.sent().is_empty());
        nose.smell(&policy, b"e5f6a7b8...");
        assert_eq!(policy.sent(), ["a1b2c3d4e5f6a7b8"]);
    }

    #[test]
    fn proxies_are_read() {
        assert_eq!(Proxy::read(" socks5://me:p@ss@1.2.3.4:1080").unwrap(), Some(Proxy { address: "1.2.3.4:1080".parse().unwrap(), login: Some(("me".into(), "p@ss".into())) }));
        assert!(Proxy::read("").unwrap().is_none() && Proxy::read("proxy.example:1080").is_err());
    }
}
