//! What a file gives away about whoever made it: wallets, mail addresses, hidden services, bots, logins, and letters that ask for money.

use std::{collections::BTreeSet, sync::LazyLock};

use regex::bytes::{Regex, RegexSet};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ClueKind {
    /// The family of a rule.
    Family,
    /// A letter that asks for money.
    Ransom,
    /// An address the file carries and also talks to.
    Server,
    Wallet,
    /// A hidden service.
    Onion,
    /// Of Telegram, or a webhook of Discord and the like.
    Bot,
    /// Where texts are left for others.
    Paste,
    Mail,
    /// A login for a server. Only its name.
    Login,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Clue {
    pub kind: ClueKind,
    pub value: String,
    /// "Bitcoin"
    pub note: String,
}

const MOST: usize = 500;

fn regex(text: &str) -> Regex {
    Regex::new(text).expect("the patterns are constants and tested")
}

static WALLET: LazyLock<Regex> = LazyLock::new(|| regex(r"(?-u)\b(?:[13LMDTX][1-9A-HJ-NP-Za-km-z]{25,34}|(?:bc1|ltc1|BC1)[02-9ac-hj-np-z]{11,71}|0x[0-9a-fA-F]{40}|[48][0-9AB][1-9A-HJ-NP-Za-km-z]{93})\b"));
static ONION: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)\b[a-z2-7]{56}\.onion\b(?:/[a-z0-9\-._~/%]{1,200})?"));
static BOT: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)(?:api\.telegram\.org/bot|\b)([0-9]{8,10}):[a-z0-9_\-]{35}\b|((?:discord(?:app)?\.com/api/webhooks|hooks\.slack\.com/services)/[a-z0-9]{6,24})/[a-z0-9_\-/]{10,90}"));
static PASTE: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)\b(?:pastebin\.com|paste\.ee|rentry\.co|hastebin\.com|ghostbin\.\w+|controlc\.com|transfer\.sh|gofile\.io|anonfiles\.com|raw\.githubusercontent\.com|t\.me|steamcommunity\.com/profiles)/[a-z0-9_\-./]{3,160}"));
static MAIL: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)\b[a-z0-9][a-z0-9._%+\-]{1,63}@(?:[a-z0-9\-]{1,63}\.){1,4}[a-z]{2,12}\b"));
static LOGIN: LazyLock<Regex> = LazyLock::new(|| regex(r"(?i-u)\b(ftps?|sftp|smtps?|mongodb(?:\+srv)?|postgres(?:ql)?|mysql|https?|socks5)://([a-z0-9._%+\-]{1,64}):[^\s@/:]{1,100}@([a-z0-9.\-]{3,200})"));
/// Each of them says little, several together a lot.
static LETTER: LazyLock<RegexSet> = LazyLock::new(|| RegexSet::new([
    r"(?i)(?:files|documents|data|network|databases)\b.{0,60}\b(?:have been|has been|were|was|are)\b.{0,30}\b(?:encrypted|locked|stolen|crypted)",
    r"(?i)\bdecrypt(?:ion|or|ing)?\b", r"(?i)\b(?:bitcoins?|btc|monero|xmr|ransom)\b", r"(?i)\btor browser\b|torproject|\.onion\b",
    r"(?i)\b(?:pay|payment|price)\b", r"(?i)\b(?:your (?:personal )?(?:id|key)|private key|unique key)\b", r"(?i)do not (?:rename|try to|modify|delete|contact)", r"(?i)\b(?:72|48|24|96) hours\b|\bdeadline\b|\bpublish(?:ed)?\b",
]).expect("the patterns are constants and tested"));

fn sum(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(Sha256::digest(bytes)).into()
}

/// The bytes of an address in base 58, if its own check fits.
fn base58(text: &str) -> Option<Vec<u8>> {
    const LETTERS: &[u8] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let mut bytes = vec![0u8; 25];
    for letter in text.bytes() {
        let mut carry = LETTERS.iter().position(|own| *own == letter)?;
        for byte in bytes.iter_mut().rev() {
            carry += usize::from(*byte) * 58;
            *byte = carry as u8;
            carry >>= 8;
        }
        if carry > 0 {
            return None;
        }
    }
    (sum(&bytes[..21])[..4] == bytes[21..]).then_some(bytes)
}

fn bech32(text: &str) -> bool {
    const LETTERS: &[u8] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
    const PARTS: [u32; 5] = [0x3b6a_57b2, 0x2650_8e6d, 0x1ea1_19fa, 0x3d42_33dd, 0x2a14_62b3];
    let text = text.to_lowercase();
    let Some((front, data)) = text.rsplit_once('1') else { return false };
    let numbers = data.bytes().map(|letter| LETTERS.iter().position(|own| *own == letter).map(|at| at as u32)).collect::<Option<Vec<_>>>();
    let Some(numbers) = numbers.filter(|numbers| numbers.len() > 6) else { return false };
    let all = front.bytes().map(|letter| u32::from(letter >> 5)).chain([0]).chain(front.bytes().map(|letter| u32::from(letter & 31))).chain(numbers);
    let check = all.fold(1u32, |check, value| {
        let top = check >> 25;
        PARTS.iter().enumerate().filter(|(bit, _)| top >> bit & 1 == 1).fold((check & 0x01ff_ffff) << 5 ^ value, |check, (_, part)| check ^ part)
    });
    check == 1 || check == 0x2bc8_30a3
}

fn wallet(text: &str) -> Option<&'static str> {
    if let Some(digits) = text.strip_prefix("0x") {
        // Numbers in a program look the same. An address has many different letters.
        let different = digits.bytes().map(|letter| letter.to_ascii_lowercase()).collect::<BTreeSet<_>>().len();
        return (different >= 9).then_some("Ethereum");
    }
    if text.to_lowercase().starts_with("bc1") || text.starts_with("ltc1") {
        return bech32(text).then_some(if text.starts_with("ltc1") { "Litecoin" } else { "Bitcoin" });
    }
    if text.len() == 95 {
        return Some("Monero");
    }
    match base58(text)?[0] {
        0 | 5 => Some("Bitcoin"),
        0x30 | 0x32 => Some("Litecoin"),
        0x1e | 0x16 => Some("Dogecoin"),
        0x41 => Some("Tron"),
        0x4c => Some("Dash"),
        _ => None,
    }
}

/// Names of samples in books and of the authors of libraries.
fn is_nobody(mail: &str) -> bool {
    const NOBODY: [&str; 14] = ["example.", ".example", "@test.", "@localhost", "@w3.org", "@microsoft.com", "@openssl.org", "@digicert.com", "@users.noreply", "@sentry", "@gnu.org", "@python.org", "@domain.com", "@email.com"];
    let mail = mail.to_lowercase();
    NOBODY.iter().any(|part| mail.contains(part)) || [".png", ".jpg", ".dll", ".exe", ".js", ".so", ".css"].iter().any(|end| mail.ends_with(end))
}

fn search(text: &[u8], found: &mut BTreeSet<Clue>) {
    let own = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let mut add = |kind, value: String, note: &str| if found.len() < MOST { found.insert(Clue { kind, value, note: note.to_owned() }); };
    for hit in WALLET.find_iter(text) {
        let text = own(hit.as_bytes());
        if let Some(coin) = wallet(&text) {
            add(ClueKind::Wallet, text, coin);
        }
    }
    ONION.find_iter(text).for_each(|hit| add(ClueKind::Onion, own(hit.as_bytes()).to_lowercase(), ""));
    // Who has the rest of it can speak for the bot.
    for hit in BOT.captures_iter(text) {
        match (hit.get(1), hit.get(2)) {
            (Some(number), _) => add(ClueKind::Bot, format!("api.telegram.org/bot{}:•••", own(number.as_bytes())), "Telegram"),
            (_, Some(hook)) => add(ClueKind::Bot, format!("{}/•••", own(hook.as_bytes())), if hook.as_bytes().starts_with(b"hooks") { "Slack" } else { "Discord" }),
            _ => {}
        }
    }
    PASTE.find_iter(text).for_each(|hit| add(ClueKind::Paste, own(hit.as_bytes()), ""));
    // The password of a login looks like the front of one.
    let logins: Vec<_> = LOGIN.find_iter(text).map(|hit| hit.range()).collect();
    MAIL.find_iter(text).filter(|hit| !logins.iter().any(|login| login.contains(&hit.start()))).map(|hit| own(hit.as_bytes())).filter(|mail| !is_nobody(mail)).for_each(|mail| add(ClueKind::Mail, mail, ""));
    LOGIN.captures_iter(text).for_each(|hit| add(ClueKind::Login, format!("{}://{}:•••@{}", own(&hit[1]).to_lowercase(), own(&hit[2]), own(&hit[3])), ""));
}

/// Whether it asks for money, and its first lines.
fn letter(name: &str, text: &str) -> Option<String> {
    const LONGEST: usize = 256 << 10;
    if text.len() > LONGEST || text.trim().is_empty() {
        return None;
    }
    let name = name.to_lowercase();
    let is_named = ["readme", "read_me", "recover", "decrypt", "restore", "how_to", "how to", "unlock", "ransom"].iter().any(|word| name.contains(word));
    let signs = LETTER.matches(text.as_bytes()).iter().count();
    (signs >= if is_named { 3 } else { 4 }).then(|| text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(600).collect())
}

/// Everything in a file or a piece of memory.
pub fn clues(bytes: &[u8], name: &str) -> Vec<Clue> {
    let mut found = BTreeSet::new();
    search(bytes, &mut found);
    // The same with two bytes for a letter.
    let (wide, _) = crate::mentions::narrow(bytes);
    search(&wide, &mut found);
    let text = match bytes {
        [0xff, 0xfe, rest @ ..] => String::from_utf16_lossy(&rest.as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>()),
        _ if bytes.len() < 256 << 10 && !bytes.contains(&0) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    };
    if let Some(text) = letter(name, &text) {
        found.insert(Clue { kind: ClueKind::Ransom, value: text, note: String::new() });
    }
    found.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(text: &str) -> Vec<(ClueKind, String, String)> {
        clues(text.as_bytes(), "a.txt").into_iter().map(|clue| (clue.kind, clue.value, clue.note)).collect()
    }

    #[test]
    fn wallets_have_to_be_right() {
        for (address, coin) in [
            ("1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa", "Bitcoin"), ("3J98t1WpEZ73CNmQviecrnyiWrnqRhWNLy", "Bitcoin"), ("bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4", "Bitcoin"), ("bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0", "Bitcoin"),
            ("0xde0B295669a9FD93d5F28D9Ec85E40f4cb697BAe", "Ethereum"),
        ] {
            assert_eq!(all(&format!("send to {address} now")), [(ClueKind::Wallet, address.to_owned(), coin.to_owned())]);
        }
        // One letter is wrong, or it is only a number.
        for wrong in ["1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNb", "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t5", "0x0000000000000000000000000000000000000001"] {
            assert_eq!(all(wrong), []);
        }
    }

    #[test]
    fn secrets_are_hidden_and_the_rest_is_found() {
        let onion = format!("{}.onion", "abcdefg234567".repeat(5).get(..56).unwrap());
        let wide: Vec<u8> = "boss@fern-mail.net".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let text = format!("http://{onion}/pay https://api.telegram.org/bot1234567890:AAabcdefghijklmnopqrstuvwxyz_123456/send https://discord.com/api/webhooks/112233445566778899/abcdefghijklmnop ftp://sam:hunter2@ftp.fern.net/x https://pastebin.com/raw/Ab12Cd someone@example.com ");
        let mut bytes = text.into_bytes();
        bytes.extend([0, 1]);
        bytes.extend(wide);
        let found = clues(&bytes, "a.bin");
        let shown: Vec<&str> = found.iter().map(|clue| clue.value.as_str()).collect();
        assert_eq!(shown, [format!("{onion}/pay").as_str(), "api.telegram.org/bot1234567890:•••", "discord.com/api/webhooks/112233445566778899/•••", "pastebin.com/raw/Ab12Cd", "boss@fern-mail.net", "ftp://sam:•••@ftp.fern.net"], "{found:?}");
        assert!(!format!("{found:?}").contains("hunter2"));
    }

    #[test]
    fn letters_that_ask_for_money_are_known() {
        let letter = "ATTENTION!\nAll your files have been encrypted. To decrypt them, buy bitcoin and pay within 72 hours.\nDo not rename them.";
        assert_eq!(clues(letter.as_bytes(), "HOW_TO_RECOVER.txt")[0].kind, ClueKind::Ransom);
        for harmless in ["The tool can encrypt and decrypt files with a private key.", "Payment is due within 14 days. Thank you for your order.", ""] {
            assert_eq!(clues(harmless.as_bytes(), "readme.txt"), []);
        }
    }
}
