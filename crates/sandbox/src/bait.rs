//! Files that look worth stealing. Nothing in them is real, and each one holds a text that exists nowhere else, so that it can be found in what goes out.

use std::{collections::hash_map::RandomState, fs, hash::{BuildHasher, Hasher}, io, path::{Path, PathBuf}};

use memchr::memmem;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Bait {
    /// Letters, tables, notes and pictures.
    Documents,
    /// Saved passwords and history of browsers.
    Browsers,
    Wallets,
    /// For servers and clouds.
    Keys,
    /// Chats, mail and games.
    Accounts,
}

/// Stands for the text that is different in every file.
const MARK: &str = "@@@@@@@@@@@@@@@@";

type File = (&'static str, &'static [u8]);

const DOCUMENTS: &[File] = &[
    (r"Documents\Rental agreement.docx", include_bytes!("../baits/document.docx")),
    (r"Documents\Budget 2026.xlsx", include_bytes!("../baits/budget.xlsx")),
    (r"Documents\Insurance.txt", b"Harbour Insurance\r\nPolicy @@@@@@@@@@@@@@@@\r\nHousehold and liability, renewed every March.\r\n"),
    (r"Documents\Taxes\2025.csv", b"date,what,amount\r\n2025-01-31,Salary,3100.00\r\n2025-02-03,Rent,-1240.00\r\n2025-02-11,Reference @@@@@@@@@@@@@@@@,-86.20\r\n2025-02-28,Salary,3100.00\r\n"),
    (r"Desktop\Notes.txt", b"call the bank on monday\r\nwifi at the cabin: @@@@@@@@@@@@@@@@\r\nbirthday present for Mira\r\n"),
    (r"Desktop\passwords.txt", b"mail      sam.fern      @@@@@@@@@@@@@@@@\r\nbank      4417 2201     Harbour!2026\r\nshop      sam.fern      pine-cone-77\r\n"),
    (r"Pictures\Holiday\IMG_2041.png", include_bytes!("../baits/picture.png")),
    (r"Pictures\Holiday\IMG_2042.png", include_bytes!("../baits/picture.png")),
    (r"Downloads\Invoice 20418.txt", b"Pine Tools\r\nInvoice 20418\r\nReference @@@@@@@@@@@@@@@@\r\nTotal 148.90, paid by card\r\n"),
];

const BROWSERS: &[File] = &[
    (r"AppData\Local\Google\Chrome\User Data\Default\Login Data", include_bytes!("../baits/logins.db")),
    (r"AppData\Local\Google\Chrome\User Data\Local State", br#"{"browser":{"enabled_labs_experiments":[]},"os_crypt":{"audit_enabled":true,"encrypted_key":"RFBBUEkBAAAA@@@@@@@@@@@@@@@@0Iyd3wEV0RGMegDAT8KX6w=="},"profile":{"info_cache":{"Default":{"name":"Sam","user_name":"sam@fern.example"}},"last_used":"Default"}}"#),
    (r"AppData\Local\Google\Chrome\User Data\Default\Bookmarks", br#"{"roots":{"bookmark_bar":{"children":[{"name":"Harbour Bank","type":"url","url":"https://bank.harbour.example/?ref=@@@@@@@@@@@@@@@@"},{"name":"Mail","type":"url","url":"https://mail.fern.example/"}],"name":"Bookmarks bar","type":"folder"}},"version":1}"#),
    (r"AppData\Local\BraveSoftware\Brave-Browser\User Data\Default\Login Data", include_bytes!("../baits/logins.db")),
    (r"AppData\Roaming\Mozilla\Firefox\profiles.ini", b"[Profile0]\r\nName=default-release\r\nIsRelative=1\r\nPath=Profiles/k3v9x2.default-release\r\nDefault=1\r\n\r\n[General]\r\nStartWithLastProfile=1\r\nVersion=2\r\n"),
    (r"AppData\Roaming\Mozilla\Firefox\Profiles\k3v9x2.default-release\logins.json", br#"{"nextId":2,"logins":[{"id":1,"hostname":"https://mail.fern.example","formSubmitURL":"https://mail.fern.example","encryptedUsername":"MDIEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECA@@@@@@@@@@@@@@@@","encryptedPassword":"MDoEEPgAAAAAAAAAAAAAAAAAAAEwFAYIKoZIhvcNAwcECPn2Tq4b","encType":1,"timesUsed":14}],"version":3}"#),
];

const WALLETS: &[File] = &[
    (r"Documents\wallet backup.txt", b"DO NOT LOSE\r\nseed: fern harbour pine cobalt ladder window orbit lemon rapid cotton @@@@@@@@@@@@@@@@\r\n"),
    (r"AppData\Roaming\Bitcoin\wallet.dat", b"\0\0\0\0\x01\0\0\0\0\0\0\0\x62\x31\x05\0\x09\0\0\0\0\x20\0\0name\"fern savings\"purpose\"receive\"mkey@@@@@@@@@@@@@@@@\x01\x04tx\0\0\0\0defaultkey\0\0\0\0"),
    (r"AppData\Roaming\Electrum\wallets\default_wallet", br#"{"addr_history":{},"keystore":{"derivation":"m/0h","pw_hash_version":1,"root_fingerprint":"5f3a9c21","seed_type":"segwit","type":"bip32","xprv":"@@@@@@@@@@@@@@@@"},"seed_version":57,"use_encryption":false,"wallet_type":"standard"}"#),
    (r"AppData\Roaming\Exodus\exodus.wallet\seed.seco", b"SECO\0\0\0\0\0\0\0\x03seco-v0-scrypt-aes\0Exodus\0@@@@@@@@@@@@@@@@\x11\x5c\xa0\x3e\x91\x27\xb8\x04\xee\x6d"),
    (r"AppData\Local\Google\Chrome\User Data\Default\Local Extension Settings\nkbihfbeogaeaoehlefnkodbefgpgknn\000003.log", b"\0\0\0\0\0\0\0\x01\0\0\0\0data{\"KeyringController\":{\"vault\":\"{\\\"data\\\":\\\"@@@@@@@@@@@@@@@@\\\",\\\"iv\\\":\\\"kq0=\\\"}\"}}"),
];

const KEYS: &[File] = &[
    (r".ssh\id_ed25519", b"-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtz\n@@@@@@@@@@@@@@@@AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA\n-----END OPENSSH PRIVATE KEY-----\n"),
    (r".ssh\known_hosts", b"build.fern.example ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAI@@@@@@@@@@@@@@@@\n"),
    (r".aws\credentials", b"[default]\naws_access_key_id = AKIAIOSFODNN7EXAMPLE\naws_secret_access_key = @@@@@@@@@@@@@@@@7MDENG/bPxRfiCYEXAMPLE\n"),
    (r".kube\config", b"apiVersion: v1\nkind: Config\nclusters:\n- name: fern\n  cluster:\n    server: https://k8s.fern.example:6443\nusers:\n- name: sam\n  user:\n    token: @@@@@@@@@@@@@@@@\n"),
    (r".docker\config.json", br#"{"auths":{"registry.fern.example":{"auth":"@@@@@@@@@@@@@@@@"}}}"#),
    (r".git-credentials", b"https://sam:@@@@@@@@@@@@@@@@@git.fern.example\n"),
    (r"AppData\Roaming\FileZilla\recentservers.xml", br#"<?xml version="1.0" encoding="UTF-8"?><FileZilla3 version="3.67.1" platform="windows"><RecentServers><Server><Host>ftp.fern.example</Host><Port>21</Port><Protocol>0</Protocol><User>sam</User><Pass encoding="base64">@@@@@@@@@@@@@@@@</Pass></Server></RecentServers></FileZilla3>"#),
    (r"AppData\Roaming\WinSCP.ini", b"[Sessions\\build]\r\nHostName=build.fern.example\r\nUserName=sam\r\nPassword=@@@@@@@@@@@@@@@@\r\n"),
];

const ACCOUNTS: &[File] = &[
    (r"AppData\Roaming\discord\Local Storage\leveldb\000005.ldb", b"\0_https://discord.com\0\x01token\x0b\x01\"dQw4w9WgXcQ:@@@@@@@@@@@@@@@@\"\0\0"),
    (r"AppData\Roaming\Telegram Desktop\tdata\key_datas", b"TDF$\x89\x0f\x4b\0@@@@@@@@@@@@@@@@\0\0\x01\x30\x9c\x17"),
    (r"AppData\Roaming\Telegram Desktop\tdata\D877F783D5D3EF8C\maps", b"TDF$\x89\x0f\x4b\0@@@@@@@@@@@@@@@@\x40\x22"),
    (r"AppData\Roaming\Thunderbird\Profiles\q7h2.default\logins.json", br#"{"logins":[{"id":1,"hostname":"imap://mail.fern.example","encryptedPassword":"MDoEEPgAAAA@@@@@@@@@@@@@@@@"}],"version":3}"#),
    (r"AppData\Local\Steam\config\loginusers.vdf", b"\"users\"\n{\n\t\"76561190000000000\"\n\t{\n\t\t\"AccountName\"\t\t\"samfern\"\n\t\t\"PersonaName\"\t\t\"@@@@@@@@@@@@@@@@\"\n\t\t\"RememberPassword\"\t\t\"1\"\n\t}\n}\n"),
];

impl Bait {
    fn files(self) -> &'static [File] {
        match self {
            Self::Documents => DOCUMENTS,
            Self::Browsers => BROWSERS,
            Self::Wallets => WALLETS,
            Self::Keys => KEYS,
            Self::Accounts => ACCOUNTS,
        }
    }
}

/// One that lies there now.
#[derive(Debug, Clone)]
pub(crate) struct Planted {
    pub(crate) path: PathBuf,
    /// Nothing for a file of the person.
    pub(crate) kind: Option<Bait>,
    pub(crate) mark: Option<String>,
    sum: u64,
}

fn mark() -> String {
    const LETTERS: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let mut state = RandomState::new().build_hasher().finish();
    let more = RandomState::new().build_hasher().finish();
    (0..MARK.len()).map(|place| {
        state = state.rotate_left(7) ^ more.wrapping_mul(place as u64 + 1);
        char::from(LETTERS[(state % LETTERS.len() as u64) as usize])
    }).collect()
}

fn sum(bytes: &[u8]) -> u64 {
    // The same every time, unlike the other one.
    let mut hasher = std::hash::DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

/// Everything that was put there, and the folders that were made for it.
#[derive(Default)]
pub(crate) struct Garden {
    pub(crate) planted: Vec<Planted>,
    pub(crate) made: Vec<PathBuf>,
}

impl Garden {
    fn put(&mut self, path: PathBuf, bytes: &[u8]) -> io::Result<bool> {
        if path.exists() {
            return Ok(false);
        }
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        self.made.extend(folder.ancestors().take_while(|folder| !folder.exists()).map(Path::to_owned));
        fs::create_dir_all(folder)?;
        fs::write(&path, bytes)?;
        Ok(true)
    }

    /// Nothing that is there already is replaced.
    pub(crate) fn plant(&mut self, home: &Path, bait: Bait) -> io::Result<()> {
        for (name, template) in bait.files() {
            let (path, own) = (home.join(name), mark());
            let mut bytes = template.to_vec();
            let at = memmem::find(template, MARK.as_bytes());
            if let Some(at) = at {
                bytes[at..at + MARK.len()].copy_from_slice(own.as_bytes());
            }
            if self.put(path.clone(), &bytes)? {
                self.planted.push(Planted { path, kind: Some(bait), mark: at.map(|_| own), sum: sum(&bytes) });
            }
        }
        Ok(())
    }

    /// A file of the person.
    pub(crate) fn add(&mut self, path: PathBuf, bytes: &[u8]) -> io::Result<()> {
        if !self.put(path.clone(), bytes)? {
            fs::write(&path, bytes)?;
        }
        self.planted.push(Planted { path, kind: None, mark: None, sum: sum(bytes) });
        Ok(())
    }
}

impl Planted {
    /// None if it is gone.
    pub(crate) fn is_changed(&self) -> Option<bool> {
        fs::read(&self.path).ok().map(|bytes| sum(&bytes) != self.sum)
    }
}

/// Where in the machine a file of the person goes: a full path, or a folder of the user such as "Documents".
pub(crate) fn place(home: &Path, to: &str, name: &str) -> PathBuf {
    let to = to.trim().trim_matches('"');
    if to.is_empty() {
        return home.join("Downloads").join(name);
    }
    let path = home.join(to.trim_start_matches(['\\', '/']));
    let path = if Path::new(to).is_absolute() { PathBuf::from(to) } else { path };
    if to.ends_with(['\\', '/']) || path.extension().is_none() { path.join(name) } else { path }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_planted_is_known_again() {
        let home = std::env::temp_dir().join(format!("RSTest_Bait_{}", std::process::id()));
        fs::create_dir_all(home.join("Desktop")).unwrap();
        fs::write(home.join(r"Desktop\Notes.txt"), "own").unwrap();
        let mut garden = Garden::default();
        for bait in [Bait::Documents, Bait::Browsers, Bait::Wallets, Bait::Keys, Bait::Accounts] {
            garden.plant(&home, bait).unwrap();
        }
        let marks: std::collections::HashSet<_> = garden.planted.iter().filter_map(|planted| planted.mark.clone()).collect();
        assert_eq!(fs::read(home.join(r"Desktop\Notes.txt")).unwrap(), b"own");
        assert!(marks.len() > 25 && marks.len() + 1 == garden.planted.len(), "all but profiles.ini have a mark of their own");
        assert!(garden.planted.iter().all(|planted| planted.is_changed() == Some(false)));
        assert!(garden.made.contains(&home.join(".ssh")) && !garden.made.contains(&home));
        fs::write(&garden.planted[0].path, "encrypted").unwrap();
        fs::remove_file(&garden.planted[1].path).unwrap();
        assert_eq!((garden.planted[0].is_changed(), garden.planted[1].is_changed()), (Some(true), None));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn own_files_find_their_place() {
        let home = Path::new(r"C:\Users\User");
        for (to, expected) in [("", r"C:\Users\User\Downloads\a.txt"), ("Documents", r"C:\Users\User\Documents\a.txt"), (r"C:\Data", r"C:\Data\a.txt"), (r"C:\Data\b.ini", r"C:\Data\b.ini"), (r"Desktop\x\", r"C:\Users\User\Desktop\x\a.txt")] {
            assert_eq!(place(home, to, "a.txt"), Path::new(expected), "{to}");
        }
    }
}
