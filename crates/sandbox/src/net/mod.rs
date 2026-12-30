//! The network of the machine. Every packet comes here, inside the machine: it is written down, and then answered by a
//! pretend internet, or passed on to the real one.

mod capture;
mod hello;
mod names;
mod pipe;
mod policy;
mod proxy;
mod secure;
mod stack;
mod talk;

use std::{
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket},
    path::Path,
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use residue_core::mask;

pub use residue_engine::sandboxed::{Protocol, Request};
pub use capture::Capture;
pub use policy::{Answers, Policy, Server, Traffic};
pub use secure::Authority;

/// What packets go through. One thread uses it.
pub trait Wire: Send {
    /// The next packet, or nothing if none came in time.
    fn receive(&mut self, patience: Duration) -> io::Result<Option<Vec<u8>>>;
    fn send(&mut self, packet: &[u8]) -> io::Result<()>;
}

/// The way to the real internet, around the wire.
pub trait Outside: Send + Sync {
    fn connect(&self, to: SocketAddrV4) -> io::Result<TcpStream>;
    fn socket(&self) -> io::Result<UdpSocket>;
    /// Who knows names.
    fn resolver(&self) -> SocketAddrV4;
    /// Datagrams do not get out this way.
    fn asks_over_connections(&self) -> bool {
        false
    }
}

#[derive(Clone)]
pub enum World {
    /// Everything exists, and nothing leaves the machine.
    Pretend,
    Real(Arc<dyn Outside>),
}

const MOST_REQUESTS: usize = 50_000;

/// What all conversations share.
pub(crate) struct Desk {
    pub(crate) begun: Instant,
    pub(crate) world: World,
    pub(crate) policy: Policy,
    /// Names that were asked for over a connection, with who asked, whom, and where it is noted.
    pub(crate) resolved: Mutex<Vec<(SocketAddrV4, SocketAddrV4, usize, Vec<u8>)>>,
    /// None leaves encrypted connections closed.
    pub(crate) authority: Option<Authority>,
    pub(crate) capture: Mutex<Capture>,
    pub(crate) names: Mutex<names::Names>,
    requests: Mutex<Vec<Request>>,
    pub(crate) left_out: AtomicU64,
    pub(crate) should_end: AtomicBool,
}

impl Desk {
    /// Writes a request down and says where, so that it can be completed later.
    pub(crate) fn note(&self, protocol: Protocol, to: SocketAddrV4, change: impl FnOnce(&mut Request)) -> usize {
        let host = self.names.lock().ok().and_then(|names| names.of(*to.ip())).unwrap_or_default();
        let mut request = Request { time: self.begun.elapsed().as_micros() as u64, protocol, host, address: to.ip().to_string(), port: to.port(), method: String::new(), url: String::new(), agent: String::new(), status: None, sent: 0, received: 0, note: String::new(), kind: String::new(), asked: vec![], answered: vec![], fingerprint: String::new() };
        change(&mut request);
        request.url = mask::address(&request.url);
        for text in [&mut request.host, &mut request.method, &mut request.url, &mut request.agent, &mut request.note] {
            *text = text.chars().filter(|letter| !letter.is_control()).take(2000).collect();
        }
        let Ok(mut requests) = self.requests.lock() else { return usize::MAX };
        if requests.len() >= MOST_REQUESTS {
            self.left_out.fetch_add(1, Relaxed);
            return usize::MAX;
        }
        requests.push(request);
        requests.len() - 1
    }

    /// A closed connection still says whom it is for. Tells whether that one is blocked, and notes it.
    pub(crate) fn is_refused(&self, place: usize, to: SocketAddrV4) -> bool {
        let host = self.requests.lock().ok().and_then(|requests| requests.get(place).map(|request| request.host.clone())).filter(|host| !host.is_empty());
        let is_blocked = self.policy.is_blocked(host.as_deref(), to, policy::Way::Tcp);
        if is_blocked {
            self.change(place, |request| request.note = "Blocked".into());
        }
        is_blocked
    }

    pub(crate) fn change(&self, place: usize, change: impl FnOnce(&mut Request)) {
        if let Some(request) = self.requests.lock().ok().as_mut().and_then(|requests| requests.get_mut(place)) {
            change(request);
        }
    }
}

pub struct Caught {
    pub requests: Vec<Request>,
    /// What is missing among them.
    pub gaps: Vec<String>,
    /// Texts of planted files that went out.
    pub sent: Vec<String>,
}

/// The network while it is on.
pub struct Net {
    desk: Arc<Desk>,
    thread: Option<JoinHandle<io::Result<()>>>,
    /// Microseconds it was on before the file began.
    ahead: u64,
    keeps_earlier: bool,
}

impl Net {
    /// `own` is the address the machine has on the wire. `capture` is the file for all packets.
    pub fn start(wire: Box<dyn Wire>, own: Ipv4Addr, world: World, authority: Option<Authority>, capture: &Path, policy: Policy) -> io::Result<Self> {
        let world = match (world, policy.proxy()) {
            (World::Real(inner), Some(proxy)) => World::Real(Arc::new(proxy::Through { inner, proxy })),
            (world, _) => world,
        };
        let desk = Arc::new(Desk { begun: Instant::now(), world, policy, resolved: Mutex::default(), authority, capture: Mutex::new(Capture::create(capture)?), names: Mutex::default(), requests: Mutex::default(), left_out: AtomicU64::new(0), should_end: AtomicBool::new(false) });
        let shared = Arc::clone(&desk);
        let thread = std::thread::Builder::new().name("network".into()).spawn(move || stack::run(wire, own, &shared))?;
        Ok(Self { desk, thread: Some(thread), ahead: 0, keeps_earlier: true })
    }

    /// The file begins now, and times are counted from here. What was asked for earlier was only Windows, unless the file itself came that way.
    pub fn begins(&mut self, was_fetched: bool) {
        self.ahead = self.desk.begun.elapsed().as_micros() as u64;
        self.keeps_earlier = was_fetched;
    }

    pub fn so_far(&self) -> usize {
        self.desk.requests.lock().map_or(0, |requests| requests.len())
    }

    /// Everything that was asked.
    pub fn stop(mut self) -> Caught {
        self.desk.should_end.store(true, Relaxed);
        let mut gaps = Vec::new();
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(Err(error))) => gaps.push(format!("The network ended early: {error}")),
            Some(Err(_)) => gaps.push("The network ended early".to_owned()),
            _ => {}
        }
        let left_out = self.desk.left_out.load(Relaxed);
        if left_out > 0 {
            gaps.push(format!("{left_out} connections or requests were too many"));
        }
        if let Ok(mut capture) = self.desk.capture.lock() {
            if capture.finish().is_err() {
                gaps.push("The packets could not be saved completely".into());
            } else if capture.is_full() {
                gaps.push("The packets were too many to keep all".into());
            }
        }
        let mut requests = self.desk.requests.lock().map(|mut requests| std::mem::take(&mut *requests)).unwrap_or_default();
        requests.retain(|request| self.keeps_earlier || request.time >= self.ahead);
        requests.iter_mut().for_each(|request| request.time = request.time.saturating_sub(self.ahead));
        Caught { requests, gaps, sent: self.desk.policy.sent() }
    }
}
