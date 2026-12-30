//! What this PC and the machine say to each other. Whatever comes from the machine may have been written by the file that ran in it.

use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
#[cfg(windows)]
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use ts_rs::TS;

pub use residue_engine::sandboxed::{Dropped, Run, Shot, Touched};

use crate::{bait::Bait, net::Traffic};

/// Both sides must be from the same version of Residue.
pub const VERSION: u32 = 4;
/// A picture of a large screen fits.
const LONGEST: usize = 16 << 20;
pub const PIECE: usize = 256 << 10;

/// Countries the machine can seem to be in: their language, their number in Windows, and their time.
pub const REGIONS: [(&str, u32, &str); 16] = [
    ("en-US", 244, "Eastern Standard Time"), ("en-GB", 242, "GMT Standard Time"), ("de-DE", 94, "W. Europe Standard Time"), ("fr-FR", 84, "Romance Standard Time"), ("es-ES", 217, "Romance Standard Time"), ("it-IT", 118, "W. Europe Standard Time"),
    ("pl-PL", 191, "Central European Standard Time"), ("ru-RU", 203, "Russian Standard Time"), ("uk-UA", 241, "FLE Standard Time"), ("tr-TR", 235, "Turkey Standard Time"), ("pt-BR", 32, "E. South America Standard Time"), ("hi-IN", 113, "India Standard Time"),
    ("zh-CN", 45, "China Standard Time"), ("ja-JP", 122, "Tokyo Standard Time"), ("ko-KR", 134, "Korea Standard Time"), ("ar-SA", 205, "Arab Standard Time"),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Network {
    #[default]
    Off,
    Simulated,
    Real,
}

/// A file of this PC that the machine gets as well.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Own {
    pub file: String,
    /// "Documents", a full path, or nothing for the folder the file runs in.
    pub to: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Options {
    /// 0 means no limit.
    pub seconds: u32,
    pub network: Network,
    /// Opens encrypted connections, inside the machine only.
    pub opens_https: bool,
    /// Presses the buttons of installers.
    pub clicks: bool,
    /// Goes to the program as it is.
    pub words: String,
    pub traffic: Traffic,
    pub baits: Vec<Bait>,
    pub own: Vec<Own>,
    /// One of `REGIONS`, or nothing.
    pub region: String,
    /// Seconds since 1970, if it should be another day in there.
    #[ts(type = "number | null")]
    pub date: Option<u64>,
    /// Loads what is behind a link and runs that, instead of opening it in the browser.
    pub fetches: bool,
    /// Which machine, by its id. The first one that is ready if it is empty.
    pub machine: String,
}

/// What the pieces after it belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Also {
    /// A place in `Options::own`.
    Own(usize),
    /// A place in the list of servers.
    Server(usize),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Job {
    /// Instead of a file.
    pub link: Option<String>,
    /// The name of the file, without a folder.
    pub name: String,
    pub options: Options,
    /// Seconds since 1970. The clock of the machine stood still.
    pub now: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ToGuest {
    /// Then come its pieces, other files, and `Go`.
    Job(Box<Job>),
    /// One more piece of the file.
    Sample(Vec<u8>),
    /// A file with YARA rules.
    Rules(String, String),
    Go,
    /// From 0 to 1 across the screen.
    Click { x: f32, y: f32, is_right: bool },
    Double { x: f32, y: f32 },
    /// Lines, up or down.
    Scroll { x: f32, y: f32, by: i32 },
    Key(u8),
    /// Held together, such as Ctrl and C.
    Keys(Vec<u8>),
    Text(String),
    /// The run goes on for so many more seconds, or without a limit if 0.
    Longer(u32),
    /// The next pieces are for something else than the file.
    Also(Also),
    Stop,
    /// Everything has arrived.
    Bye,
    /// The mouse is there now.
    Move { x: f32, y: f32 },
}

/// Where a file from the machine belongs. It is never a path, so that it cannot lead anywhere else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Place {
    Steps,
    Names,
    Stacks,
    Details,
    About,
    /// A piece of memory, by its place in the list, and its kind.
    Held(u32, HeldEnding),
    Activity,
    Changes,
    Packets,
    Screen(u32),
    Dropped(u32),
    Run,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HeldEnding {
    Mapped,
    Code32,
    Code64,
    Bin,
}

impl HeldEnding {
    pub const ALL: [(Self, &'static str); 4] = [(Self::Mapped, "mapped"), (Self::Code32, "code32"), (Self::Code64, "code64"), (Self::Bin, "bin")];

    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(ending, _)| *ending == self).map_or("bin", |(_, name)| name)
    }
}

/// How the run goes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "RunState")]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// 0 means no limit.
    pub seconds: u32,
    pub steps: usize,
    #[ts(type = "number")]
    pub lost: u64,
    pub processes: usize,
    pub requests: usize,
    pub clicks: usize,
    /// The program and everything that it started. The machine goes on until somebody ends the run, or its time is up.
    pub has_ended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToHost {
    /// Its version, and what Windows it is.
    Ready(u32, String),
    State(State),
    /// What it looks like now, as PNG.
    Screen(Vec<u8>),
    /// It is over, and is being put together.
    Closing,
    File(Place, u64),
    Piece(Vec<u8>),
    Done,
    Failed(String),
    /// It is not ready yet. Only while it is made, and then it hangs up and waits for the next call.
    Preparing(Preparing),
}

/// What the machine does before it is ready.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preparing {
    /// It is quiet, and is being read.
    pub is_reading: bool,
    /// Percent.
    pub processor: u8,
    pub disk: u8,
    /// Seconds without much to do, and how many are needed.
    pub quiet: u32,
    pub needed: u32,
}

pub struct Ears(Box<dyn Read + Send>);
pub struct Mouth(Box<dyn Write + Send>);

/// Both directions, each for a thread of its own.
pub fn over_stream(stream: TcpStream) -> io::Result<(Ears, Mouth)> {
    Ok((Ears(Box::new(stream.try_clone()?)), Mouth(Box::new(stream))))
}

/// Through files in a shared folder, for machines without another way. `is_host` says who we are.
pub fn over_folder(folder: &Path, is_host: bool, patience: Duration) -> io::Result<(Ears, Mouth)> {
    fs::create_dir_all(folder)?;
    let (own, other) = if is_host { ("host", "guest") } else { ("guest", "host") };
    let new = |name| Pile { folder: folder.to_owned(), name, next: 0, bytes: vec![], patience };
    Ok((Ears(Box::new(Taker { pile: new(other), at: 0 })), Mouth(Box::new(new(own)))))
}

impl Ears {
    pub fn hear<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        let mut size = [0; 4];
        self.0.read_exact(&mut size)?;
        let size = u32::from_le_bytes(size) as usize;
        if size > LONGEST {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "The machine said something that makes no sense"));
        }
        // The room grows with what really comes.
        let mut bytes = Vec::new();
        if (&mut self.0).take(size as u64).read_to_end(&mut bytes)? < size {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        postcard::from_bytes(&bytes).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "The machine said something that makes no sense"))
    }
}

impl Mouth {
    pub fn say<T: Serialize>(&mut self, words: &T) -> io::Result<()> {
        let bytes = postcard::to_stdvec(words).map_err(io::Error::other)?;
        self.0.write_all(&(bytes.len() as u32).to_le_bytes())?;
        self.0.write_all(&bytes)?;
        self.0.flush()
    }
}

/// Files that are written one after the other and taken away by the other side.
struct Pile {
    folder: PathBuf,
    name: &'static str,
    next: u64,
    bytes: Vec<u8>,
    patience: Duration,
}

impl Pile {
    fn file(&self, number: u64) -> PathBuf {
        self.folder.join(format!("{}-{number}", self.name))
    }
}

impl Write for Pile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        const AHEAD: u64 = 32;
        if self.bytes.is_empty() {
            return Ok(());
        }
        let since = Instant::now();
        while self.next >= AHEAD && self.file(self.next - AHEAD).exists() {
            if since.elapsed() > self.patience {
                return Err(io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let (part, whole) = (self.folder.join(format!("{}-part", self.name)), self.file(self.next));
        fs::write(&part, &self.bytes)?;
        fs::rename(part, whole)?;
        self.bytes.clear();
        self.next += 1;
        Ok(())
    }
}

struct Taker {
    pile: Pile,
    at: usize,
}

impl Read for Taker {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        #[cfg(windows)]
        const REPARSE_POINT: u32 = 0x400;
        #[cfg(windows)]
        const NOT_THROUGH_LINKS: u32 = 0x0020_0000;
        let since = Instant::now();
        while self.at == self.pile.bytes.len() {
            let path = self.pile.file(self.pile.next);
            let mut options = OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            options.custom_flags(NOT_THROUGH_LINKS);
            match options.open(&path) {
                Ok(file) => {
                    // A link could lead to a file of this PC.
                    let about = file.metadata()?;
                    #[cfg(windows)]
                    let is_link = about.file_attributes() & REPARSE_POINT != 0;
                    #[cfg(not(windows))]
                    let is_link = fs::symlink_metadata(&path).map(|meta| meta.file_type().is_symlink()).unwrap_or(false);
                    if is_link || about.len() > LONGEST as u64 + 4 {
                        return Err(io::ErrorKind::InvalidData.into());
                    }
                    self.pile.bytes.clear();
                    file.take(LONGEST as u64 + 4).read_to_end(&mut self.pile.bytes)?;
                    self.at = 0;
                    self.pile.next += 1;
                    let _ = fs::remove_file(path);
                }
                Err(_) if since.elapsed() > self.pile.patience => return Err(io::ErrorKind::TimedOut.into()),
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        }
        let count = buffer.len().min(self.pile.bytes.len() - self.at);
        buffer[..count].copy_from_slice(&self.pile.bytes[self.at..self.at + count]);
        self.at += count;
        Ok(count)
    }
}

/// Sends a file in pieces.
pub(crate) fn send_file(mouth: &mut Mouth, place: Place, file: &Path) -> io::Result<()> {
    let mut file = File::open(file)?;
    let size = file.metadata()?.len();
    mouth.say(&ToHost::File(place, size))?;
    let mut left = size;
    let mut piece = vec![0; PIECE];
    while left > 0 {
        let count = left.min(PIECE as u64) as usize;
        file.read_exact(&mut piece[..count])?;
        mouth.say(&ToHost::Piece(piece[..count].to_vec()))?;
        left -= count as u64;
    }
    Ok(())
}
