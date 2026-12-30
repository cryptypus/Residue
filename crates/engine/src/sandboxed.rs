//! What a run in the sandbox leaves behind, next to its timeline.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::clues::Trace;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Protocol {
    Dns,
    Http,
    Https,
    /// Encrypted, and not opened.
    Tls,
    Smtp,
    Ftp,
    Tcp,
    Udp,
}

/// Something asked over the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// Microseconds since the start.
    #[ts(type = "number")]
    pub time: u64,
    pub protocol: Protocol,
    /// The name, if one was asked for before.
    pub host: String,
    pub address: String,
    pub port: u16,
    /// "GET", "A" or nothing.
    pub method: String,
    /// The address without secrets.
    pub url: String,
    pub agent: String,
    pub status: Option<u16>,
    #[ts(type = "number")]
    pub sent: u64,
    #[ts(type = "number")]
    pub received: u64,
    /// "Certificate not accepted" and the like.
    pub note: String,
    /// "text/html", as the answer says.
    #[serde(default)]
    pub kind: String,
    /// The lines of the request and of the answer, without secrets.
    #[serde(default)]
    pub asked: Vec<String>,
    #[serde(default)]
    pub answered: Vec<String>,
    /// JA3 of an encrypted connection. The same program always has the same.
    #[serde(default)]
    pub fingerprint: String,
}

/// A picture that was kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Shot {
    /// Microseconds since the start.
    #[ts(type = "number")]
    pub time: u64,
    /// The button that was pressed right after it.
    pub pressed: Option<String>,
}

/// A file that was written and still there in the end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Dropped {
    pub path: String,
    #[ts(type = "number")]
    pub size: u64,
    /// False if it was too large to bring along.
    pub is_kept: bool,
}

/// A planted file, and what became of it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Touched {
    pub path: String,
    /// "documents", or "own" for a file of the person.
    pub kind: String,
    /// "opened", "read", "changed", "gone" and "sent".
    pub acts: Vec<String>,
    /// "app.exe 77"
    pub by: Vec<String>,
}

/// Everything that is not in the timeline.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Run {
    pub seconds: u32,
    pub ended: String,
    pub shots: Vec<Shot>,
    pub dropped: Vec<Dropped>,
    pub requests: Vec<Request>,
    pub gaps: Vec<String>,
    pub baits: Vec<Touched>,
    /// Found on this PC afterwards.
    pub clues: Vec<Trace>,
}
