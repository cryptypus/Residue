//! What an encrypted connection says about itself before it is closed: JA3, by which programs are recognised.

use md5::{Digest, Md5};

struct Rest<'a>(&'a [u8]);

impl<'a> Rest<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (own, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(own)
    }

    fn number(&mut self, size: usize) -> Option<usize> {
        Some(self.take(size)?.iter().fold(0, |all, byte| all << 8 | usize::from(*byte)))
    }

    /// A piece with its length in front.
    fn piece(&mut self, size: usize) -> Option<Rest<'a>> {
        let count = self.number(size)?;
        self.take(count).map(Rest)
    }
}

/// Browsers put some numbers in only to keep others flexible.
fn is_filler(number: usize) -> bool {
    number & 0x0f0f == 0x0a0a && number >> 8 == number & 0xff
}

fn list(numbers: impl Iterator<Item = usize>) -> String {
    numbers.filter(|number| !is_filler(*number)).map(|number| number.to_string()).collect::<Vec<_>>().join("-")
}

fn pairs(bytes: &[u8]) -> impl Iterator<Item = usize> {
    bytes.as_chunks::<2>().0.iter().map(|pair| usize::from(u16::from_be_bytes(*pair)))
}

fn describe(first: &[u8]) -> Option<String> {
    let mut record = Rest(first);
    if record.take(3)?.first() != Some(&0x16) {
        return None;
    }
    let mut hello = record.piece(2)?;
    if hello.number(1)? != 1 {
        return None;
    }
    let mut hello = hello.piece(3)?;
    let version = hello.number(2)?;
    hello.take(32)?;
    hello.piece(1)?;
    let ciphers = list(pairs(hello.piece(2)?.0));
    hello.piece(1)?;
    let (mut kinds, mut groups, mut formats) = (vec![], String::new(), String::new());
    if let Some(mut all) = hello.piece(2) {
        while !all.0.is_empty() {
            let (kind, mut own) = (all.number(2)?, all.piece(2)?);
            kinds.push(kind);
            match kind {
                10 => groups = list(pairs(own.piece(2)?.0)),
                11 => formats = list(own.piece(1)?.0.iter().map(|byte| usize::from(*byte))),
                _ => {}
            }
        }
    }
    Some(format!("{version},{ciphers},{},{groups},{formats}", list(kinds.into_iter())))
}

/// Nothing if it is cut off or something else.
pub(crate) fn fingerprint(first: &[u8]) -> Option<String> {
    describe(first).map(|text| Md5::digest(text).iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hello_is_described() {
        let mut body = vec![3, 3];
        body.extend([7; 32]);
        body.extend([0, 0, 6, 0x0a, 0x0a, 0x13, 0x01, 0xc0, 0x2f, 1, 0]);
        let extensions = [0x1a, 0x1a, 0, 0, 0, 10, 0, 6, 0, 4, 0x2a, 0x2a, 0, 29, 0, 11, 0, 2, 1, 0];
        body.extend([0, extensions.len() as u8]);
        body.extend(extensions);
        let mut hello = vec![0x16, 3, 1, 0, body.len() as u8 + 4, 1, 0, 0, body.len() as u8];
        hello.extend(&body);
        assert_eq!(describe(&hello).as_deref(), Some("771,4865-49199,10-11,29,0"));
        assert_eq!(fingerprint(&hello).unwrap().len(), 32);
        for size in 0..hello.len() {
            assert_eq!(fingerprint(&hello[..size]), None);
        }
        assert_eq!(fingerprint(b"GET / HTTP/1.1"), None);
    }
}
