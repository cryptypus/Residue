//! Understands the raw events of Windows. The layouts come from the manifests of the providers themselves.
//! Anything that is too short or unknown is left out and never guessed.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    File,
    Registry,
    Process,
    Network,
    Dns,
    Tasks,
    Wmi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `is_new` means that the file did not exist before.
    FileOpened { object: u64, path: String, is_new: bool },
    FileRead { object: u64, bytes: u32 },
    FileWritten { object: u64, bytes: u32 },
    FileDeleted { path: String },
    FileRenamed { object: u64, path: String },
    /// `base` and `name` together are the path. Either may be empty or incomplete.
    KeyOpened { base_object: u64, object: u64, base: String, name: String, is_new: bool },
    KeyClosed { object: u64 },
    KeyDeleted { object: u64, key: String },
    ValueRead { object: u64, key: String, value: String },
    ValueSet { object: u64, key: String, value: String },
    ValueDeleted { object: u64, key: String, value: String },
    Started { process: u32, parent: u32, image: String },
    Stopped { process: u32 },
    Traffic { process: u32, protocol: Protocol, is_incoming: bool, is_new: bool, bytes: u32, address: IpAddr, port: u16 },
    Resolved { name: String, addresses: Vec<IpAddr> },
    /// The service of Windows does the work, so this does not say for whom.
    Task { name: String, change: Change },
    /// A question or an order to the management service of Windows.
    Asked { process: u32, question: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Created,
    Changed,
    Deleted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Protocol {
    Tcp,
    Udp,
}

/// Reads fields one after the other. Every step can fail, and then the whole event is dropped.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (now, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*now)
    }
    fn skip(&mut self, count: usize) -> Option<()> {
        self.0 = self.0.get(count..)?;
        Some(())
    }
    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn text(&mut self) -> Option<String> {
        let mut units = Vec::new();
        loop {
            // The last text of an event may end with the event.
            let Some(unit) = self.take().map(u16::from_le_bytes) else { return Some(String::from_utf16_lossy(&units)) };
            if unit == 0 {
                return Some(String::from_utf16_lossy(&units));
            }
            units.push(unit);
        }
    }
}

const SUCCESS: u32 = 0;

pub fn parse(source: Source, id: u16, version: u8, data: &[u8]) -> Option<Event> {
    let fields = Fields(data);
    match source {
        Source::File => file(id, version, fields),
        Source::Registry => registry(id, fields),
        Source::Process => process(id, version, fields),
        Source::Network => network(id, data),
        Source::Dns if id == 3008 => answer(fields),
        Source::Dns => None,
        Source::Tasks => task(id, fields),
        Source::Wmi if id == 11 => question(fields),
        Source::Wmi => None,
    }
}

fn file(id: u16, version: u8, mut fields: Fields) -> Option<Event> {
    // Version 0 has the thread as a pointer before the object. Version 1 has it as a number later.
    let is_old = version == 0;
    if matches!(id, 15 | 16) {
        fields.u64()?;
    }
    fields.u64()?;
    if is_old {
        fields.u64()?;
    }
    let object = fields.u64()?;
    match id {
        12 | 30 => {
            fields.skip(if is_old { 12 } else { 16 })?;
            Some(Event::FileOpened { object, path: fields.text().filter(|path| !path.is_empty())?, is_new: id == 30 })
        }
        15 | 16 => {
            fields.skip(if is_old { 8 } else { 12 })?;
            let bytes = fields.u32()?;
            Some(if id == 15 { Event::FileRead { object, bytes } } else { Event::FileWritten { object, bytes } })
        }
        26 | 27 => {
            fields.skip(if is_old { 20 } else { 24 })?;
            let path = fields.text().filter(|path| !path.is_empty())?;
            Some(if id == 26 { Event::FileDeleted { path } } else { Event::FileRenamed { object, path } })
        }
        _ => None,
    }
}

fn registry(id: u16, mut fields: Fields) -> Option<Event> {
    match id {
        1 | 2 => {
            let (base_object, object, status, disposition) = (fields.u64()?, fields.u64()?, fields.u32()?, fields.u32()?);
            let (base, name) = (fields.text()?, fields.text()?);
            // 1 means created, 2 means that it was there already.
            (status == SUCCESS).then_some(Event::KeyOpened { base_object, object, base, name, is_new: id == 1 && disposition == 1 })
        }
        3 | 13 => {
            let (object, status) = (fields.u64()?, fields.u32()?);
            let key = fields.text()?;
            (status == SUCCESS).then_some(if id == 3 { Event::KeyDeleted { object, key } } else { Event::KeyClosed { object } })
        }
        5..=7 => {
            let (object, status) = (fields.u64()?, fields.u32()?);
            if id != 6 {
                fields.skip(8)?;
            }
            let (key, value) = (fields.text()?, fields.text()?);
            (status == SUCCESS).then_some(match id {
                5 => Event::ValueSet { object, key, value },
                6 => Event::ValueDeleted { object, key, value },
                _ => Event::ValueRead { object, key, value },
            })
        }
        _ => None,
    }
}

fn process(id: u16, version: u8, mut fields: Fields) -> Option<Event> {
    let process = fields.u32()?;
    if id == 2 {
        return Some(Event::Stopped { process });
    }
    if id != 1 {
        return None;
    }
    if version >= 3 {
        fields.skip(16)?;
        let parent = fields.u32()?;
        fields.skip(24)?;
        // A security id: a small header that says how many numbers follow.
        let count = usize::from(*fields.0.get(1)?);
        fields.skip(8 + 4 * count)?;
        return Some(Event::Started { process, parent, image: fields.text()? });
    }
    fields.skip(8)?;
    let parent = fields.u32()?;
    fields.skip(if version == 0 { 4 } else { 8 })?;
    Some(Event::Started { process, parent, image: fields.text()? })
}

/// Process, size, remote address, local address, remote port, local port. Ports are in network order.
fn network(id: u16, data: &[u8]) -> Option<Event> {
    let (protocol, is_incoming, is_new, is_v6) = match id {
        10 | 26 => (Protocol::Tcp, false, false, id == 26),
        11 | 27 => (Protocol::Tcp, true, false, id == 27),
        12 | 28 => (Protocol::Tcp, false, true, id == 28),
        15 | 31 => (Protocol::Tcp, true, true, id == 31),
        42 | 58 => (Protocol::Udp, false, false, id == 58),
        43 | 59 => (Protocol::Udp, true, false, id == 59),
        _ => return None,
    };
    let mut fields = Fields(data);
    let (process, bytes) = (fields.u32()?, fields.u32()?);
    let address = if is_v6 {
        let remote = IpAddr::from(Ipv6Addr::from(fields.take::<16>()?)).to_canonical();
        fields.skip(16)?;
        remote
    } else {
        let remote = IpAddr::from(Ipv4Addr::from(fields.take::<4>()?));
        fields.skip(4)?;
        remote
    };
    let port = u16::from_be_bytes(fields.take()?);
    fields.take::<2>()?;
    Some(Event::Traffic { process, protocol, is_incoming, is_new, bytes: if is_new { 0 } else { bytes }, address, port })
}

/// Name, type, options, status, results. The results look like `type:  5 other.name;::ffff:1.2.3.4;`.
fn answer(mut fields: Fields) -> Option<Event> {
    let name = fields.text()?.trim_end_matches('.').to_lowercase();
    fields.skip(12)?;
    if fields.u32()? != SUCCESS {
        return None;
    }
    let addresses: Vec<IpAddr> = fields.text()?.split(';').filter_map(|part| part.trim().parse::<IpAddr>().ok()).map(|address| address.to_canonical()).take(64).collect();
    // Any program can ask for any name, so only what looks like one is taken.
    let is_name = (1..=253).contains(&name.len()) && name.chars().all(|letter| letter.is_alphanumeric() || matches!(letter, '.' | '-' | '_'));
    (is_name && !addresses.is_empty()).then_some(Event::Resolved { name, addresses })
}

fn task(id: u16, mut fields: Fields) -> Option<Event> {
    let change = match id {
        106 => Change::Created,
        140 => Change::Changed,
        141 => Change::Deleted,
        _ => return None,
    };
    Some(Event::Task { name: fields.text().filter(|name| !name.is_empty())?, change })
}

/// Two ids, what is asked, the PC twice, the person, and who asks.
fn question(mut fields: Fields) -> Option<Event> {
    fields.text()?;
    fields.skip(8)?;
    let question = fields.text()?;
    for _ in 0..3 {
        fields.text()?;
    }
    Some(Event::Asked { process: fields.u32()?, question })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn reads_tasks_and_questions() {
        let data = [wide(r"\RSTest_Task"), wide("PC\\me")].concat();
        assert_eq!(parse(Source::Tasks, 106, 0, &data), Some(Event::Task { name: r"\RSTest_Task".into(), change: Change::Created }));
        assert_eq!(parse(Source::Tasks, 200, 0, &data), None);
        let data = [wide("{id}"), vec![0; 8], wide("SELECT * FROM Win32_BIOS"), wide("PC"), wide("PC"), wide("me"), 42u32.to_le_bytes().to_vec(), vec![0; 8], wide("root")].concat();
        assert_eq!(parse(Source::Wmi, 11, 0, &data), Some(Event::Asked { process: 42, question: "SELECT * FROM Win32_BIOS".into() }));
        assert_eq!(parse(Source::Wmi, 11, 0, &data[..30]), None);
    }
}
