//! Questions for names, and who has which address.

use std::{collections::HashMap, net::Ipv4Addr};

#[derive(Default)]
pub(crate) struct Names {
    by_name: HashMap<String, Ipv4Addr>,
    by_address: HashMap<Ipv4Addr, String>,
}

/// Addresses that nobody in the real internet has.
const FIRST: u32 = 0xc612_0101;
const MOST: usize = 60_000;
const ADDRESS: u16 = 1;

pub(crate) struct Question {
    pub(crate) name: String,
    pub(crate) kind: u16,
    /// Where the question ends in the packet.
    end: usize,
}

impl Question {
    pub(crate) fn read(packet: &[u8]) -> Option<Self> {
        if packet.len() < 12 || packet[2] & 0x80 != 0 || packet[4..6] != [0, 1] {
            return None;
        }
        let (name, at) = name_at(packet, 12)?;
        let kind = u16::from_be_bytes(packet.get(at..at + 2)?.try_into().ok()?);
        packet.get(at + 2..at + 4)?;
        Some(Self { name, kind, end: at + 4 })
    }

    pub(crate) fn kind_name(&self) -> String {
        match self.kind {
            1 => "A".into(), 2 => "NS".into(), 5 => "CNAME".into(), 12 => "PTR".into(), 15 => "MX".into(), 16 => "TXT".into(), 28 => "AAAA".into(), 33 => "SRV".into(), 65 => "HTTPS".into(),
            other => format!("Type {other}"),
        }
    }

    /// An answer with one address, or an empty one.
    pub(crate) fn answer(&self, packet: &[u8], address: Option<Ipv4Addr>) -> Vec<u8> {
        self.reply(packet, address, 0)
    }

    /// There is no such name.
    pub(crate) fn refuse(&self, packet: &[u8]) -> Vec<u8> {
        self.reply(packet, None, 3)
    }

    fn reply(&self, packet: &[u8], address: Option<Ipv4Addr>, code: u8) -> Vec<u8> {
        let count = u8::from(address.is_some());
        let mut answer = vec![packet[0], packet[1], 0x81, 0x80 | code, 0, 1, 0, count, 0, 0, 0, 0];
        answer.extend_from_slice(&packet[12..self.end]);
        if let Some(address) = address {
            answer.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4]);
            answer.extend_from_slice(&address.octets());
        }
        answer
    }
}

/// The name at a place, and where it ends there. Follows references, but not forever.
fn name_at(packet: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut name, mut end) = (String::new(), None);
    for _ in 0..128 {
        let size = usize::from(*packet.get(at)?);
        match size {
            0 => return Some((name, end.unwrap_or(at + 1))),
            1..64 => {
                if !name.is_empty() {
                    name.push('.');
                }
                name.push_str(&String::from_utf8_lossy(packet.get(at + 1..at + 1 + size)?));
                at += 1 + size;
            }
            0xc0.. => {
                end.get_or_insert(at + 2);
                at = (size & 0x3f) << 8 | usize::from(*packet.get(at + 1)?);
            }
            _ => return None,
        }
        if name.len() > 255 {
            return None;
        }
    }
    None
}

impl Names {
    pub(crate) fn of(&self, address: Ipv4Addr) -> Option<String> {
        self.by_address.get(&address).cloned()
    }

    fn learn(&mut self, name: &str, address: Ipv4Addr) {
        if self.by_address.len() < MOST {
            self.by_address.insert(address, name.to_owned());
        }
    }

    /// The pretend address of a name. It stays the same.
    pub(crate) fn invent(&mut self, name: &str) -> Option<Ipv4Addr> {
        let name = name.to_lowercase();
        // Windows asks for these to find out whether it is online.
        if name == "dns.msftncsi.com" {
            return Some(Ipv4Addr::new(131, 107, 255, 255));
        }
        if let Some(address) = self.by_name.get(&name) {
            return Some(*address);
        }
        if self.by_name.len() >= MOST {
            return None;
        }
        let address = Ipv4Addr::from(FIRST + self.by_name.len() as u32);
        self.by_name.insert(name.clone(), address);
        self.learn(&name, address);
        Some(address)
    }

    pub(crate) fn resolve(&mut self, question: &Question) -> Option<Ipv4Addr> {
        if question.kind == ADDRESS { self.invent(&question.name) } else { None }
    }

    /// Reads who has which address out of a real answer.
    pub(crate) fn read(&mut self, packet: &[u8]) {
        let Some(count) = packet.get(6..8).map(|bytes| u16::from_be_bytes([bytes[0], bytes[1]])) else { return };
        let Some((asked, mut at)) = name_at(packet, 12).map(|(name, at)| (name, at + 4)) else { return };
        for _ in 0..count.min(64) {
            let Some((_, end)) = name_at(packet, at) else { return };
            let Some(head) = packet.get(end..end + 10) else { return };
            let size = usize::from(u16::from_be_bytes([head[8], head[9]]));
            let Some(data) = packet.get(end + 10..end + 10 + size) else { return };
            if let ([0, 1], &[a, b, c, d]) = (&head[..2], data) {
                self.learn(&asked, Ipv4Addr::new(a, b, c, d));
            }
            at = end + 10 + size;
        }
    }
}
