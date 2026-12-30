//! The other end of a connection.

use std::{
    io::{self, Read, Write},
    net::{SocketAddrV4, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};

use rustls::{ClientConnection, ServerConnection, StreamOwned, pki_types::ServerName, server::Acceptor};

use residue_core::mask;

use super::{Answers, Authority, Desk, Protocol, World, hello, pipe::Pipe, policy::{Nose, Way}, secure};

const HEAD: usize = 64 << 10;

/// What was read to find out what it is comes first.
struct Again<S> {
    first: io::Cursor<Vec<u8>>,
    rest: S,
}

impl<S: Read> Read for Again<S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.first.read(buffer)? { 0 => self.rest.read(buffer), count => Ok(count) }
    }
}

impl<S: Write> Write for Again<S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.rest.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.rest.flush()
    }
}

/// Counts for the list of requests.
struct Counted<'a, S> {
    stream: S,
    desk: &'a Desk,
    place: usize,
    nose: Nose,
}

impl<S: Read> Read for Counted<'_, S> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.stream.read(buffer)?;
        self.nose.smell(&self.desk.policy, &buffer[..count]);
        self.desk.change(self.place, |request| request.sent += count as u64);
        Ok(count)
    }
}

impl<S: Write> Write for Counted<'_, S> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = self.stream.write(bytes)?;
        self.desk.change(self.place, |request| request.received += count as u64);
        Ok(count)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

pub(crate) fn talk(mut pipe: Pipe, to: SocketAddrV4, desk: &Arc<Desk>) {
    let name = desk.names.lock().ok().and_then(|names| names.of(*to.ip()));
    if let Some(words) = desk.policy.greeting(name.as_deref(), to) {
        let place = desk.note(Protocol::Tcp, to, |request| request.note = "Answered by you".into());
        pipe.patience = Duration::from_secs(30);
        let mut stream = Counted { stream: pipe, desk, place, nose: Nose::default() };
        let _ = stream.write_all(words).and_then(|()| io::copy(&mut stream, &mut io::sink()));
        return;
    }
    // Some wait for the other side to speak first.
    let waits = matches!(to.port(), 21 | 25 | 110 | 143 | 587);
    pipe.patience = Duration::from_millis(if waits { 300 } else { 3000 });
    let mut first = vec![0; 16 << 10];
    let count = pipe.read(&mut first).unwrap_or(0);
    first.truncate(count);
    pipe.patience = Duration::from_secs(30);
    let is_secure = first.starts_with(&[0x16, 0x03]);
    let mut stream = Again { first: io::Cursor::new(first.clone()), rest: pipe };
    let print = hello::fingerprint(&first).unwrap_or_default();
    if let Some(authority) = desk.authority.as_ref().filter(|_| is_secure) {
        secured(stream, to, authority, &print, desk);
    } else if let World::Real(outside) = &desk.world && !(is_http(&first) && desk.policy.is_served(name.as_deref(), to)) {
        let place = if is_http(&first) { None } else { Some(closed(&first, is_secure, to, &print, desk)) };
        if place.is_some_and(|place| desk.is_refused(place, to)) {
            return;
        }
        match outside.connect(to).and_then(|server| server.set_nonblocking(true).map(|()| server)) {
            Ok(server) => {
                stream.rest.patience = Duration::ZERO;
                relay(stream, Patient(server), Watch::new(desk, to, Protocol::Http, print, place));
            }
            Err(error) => {
                let place = place.unwrap_or_else(|| desk.note(Protocol::Http, to, |_| {}));
                desk.change(place, |request| request.note = error.to_string());
            }
        }
    } else if is_http(&first) {
        let _ = serve(stream, to, Protocol::Http, "", desk);
    } else if is_secure {
        closed(&first, true, to, &print, desk);
    } else {
        let protocol = match to.port() { 21 => Protocol::Ftp, 25 | 587 => Protocol::Smtp, _ => Protocol::Tcp };
        let place = desk.note(protocol, to, |_| {});
        let mut stream = Counted { stream, desk, place, nose: Nose::default() };
        let _ = if waits { chat(&mut stream, protocol) } else { io::copy(&mut stream, &mut io::sink()).map(drop) };
    }
}

/// Notes a connection whose contents stay closed. An encrypted one still says whom it is for.
fn closed(first: &[u8], is_secure: bool, to: SocketAddrV4, print: &str, desk: &Desk) -> usize {
    if !is_secure {
        return desk.note(Protocol::Tcp, to, |_| {});
    }
    let mut acceptor = Acceptor::default();
    let name = acceptor.read_tls(&mut &*first).ok().and_then(|_| acceptor.accept().ok().flatten()).and_then(|accepted| accepted.client_hello().server_name().map(str::to_owned));
    desk.note(Protocol::Tls, to, |request| {
        print.clone_into(&mut request.fingerprint);
        if let Some(name) = name {
            request.host = name;
        }
    })
}

fn secured(mut stream: Again<Pipe>, to: SocketAddrV4, authority: &Authority, print: &str, desk: &Arc<Desk>) {
    let mut acceptor = Acceptor::default();
    let accepted = loop {
        match acceptor.read_tls(&mut stream) {
            Ok(1..) => {}
            _ => {
                desk.note(Protocol::Tls, to, |request| request.note = "Ended before it began".into());
                return;
            }
        }
        match acceptor.accept() {
            Ok(Some(accepted)) => break accepted,
            Ok(None) => {}
            Err(_) => {
                desk.note(Protocol::Tls, to, |request| request.note = "Not understood".into());
                return;
            }
        }
    };
    let known = desk.names.lock().ok().and_then(|names| names.of(*to.ip()));
    let asked = accepted.client_hello().server_name().map(str::to_owned);
    let name = asked.or(known).unwrap_or_else(|| to.ip().to_string());
    let is_blocked = desk.policy.is_blocked(Some(&name), to, Way::Tcp);
    let Ok(config) = authority.server(&name, desk) else { return };
    let opened = accepted.into_connection(config).map_err(|(error, _)| error.to_string()).and_then(|mut secure| {
        while secure.is_handshaking() {
            secure.complete_io(&mut stream).map_err(|error| error.to_string())?;
        }
        Ok(secure)
    });
    let refused = |note: String| {
        desk.note(Protocol::Tls, to, |request| {
            request.host = name.clone();
            request.note = note;
            print.clone_into(&mut request.fingerprint);
        });
    };
    if is_blocked {
        return refused("Blocked".into());
    }
    let secure: ServerConnection = match opened {
        Ok(secure) => secure,
        // It only trusts certificates it knows. That is its right, and nothing gets around it.
        Err(_) => return refused("The program did not accept the certificate of the machine".into()),
    };
    let outside = match &desk.world {
        World::Real(outside) if !desk.policy.is_served(Some(&name), to) => outside,
        _ => {
            if serve(StreamOwned::new(secure, stream), to, Protocol::Https, print, desk).is_ok_and(|count| count == 0) {
                refused("Opened, but nothing was asked".into());
            }
            return;
        }
    };
    let server = outside.connect(to).and_then(|server| {
        let to = ServerName::try_from(name.clone()).map_err(io::Error::other)?;
        let mut server = StreamOwned::new(ClientConnection::new(secure::client()?, to).map_err(io::Error::other)?, server);
        while server.conn.is_handshaking() {
            server.conn.complete_io(&mut server.sock)?;
        }
        let (secure, server) = server.into_parts();
        server.set_nonblocking(true)?;
        Ok(StreamOwned::new(secure, Patient(server)))
    });
    match server {
        Ok(server) => {
            stream.rest.patience = Duration::ZERO;
            relay(StreamOwned::new(secure, stream), server, Watch::new(desk, to, Protocol::Https, print.to_owned(), None));
        }
        Err(error) => refused(error.to_string()),
    }
}

/// Reading does not wait, but writing does.
struct Patient(TcpStream);

impl Read for Patient {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for Patient {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let since = Instant::now();
        loop {
            match self.0.write(bytes) {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock && since.elapsed() < Duration::from_secs(30) => std::thread::sleep(Duration::from_millis(1)),
                result => return result,
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// Passes bytes on in both directions and reads along.
fn relay(mut program: impl Read + Write, mut server: impl Read + Write, mut watch: Watch) {
    const IDLE: Duration = Duration::from_secs(120);
    let mut buffer = vec![0; 32 << 10];
    let (mut last, mut has_program_ended) = (Instant::now(), false);
    // One direction. Tells whether something came, and None at the end.
    let mut pass = |from: &mut dyn Read, to: &mut dyn Write, seen: &mut dyn FnMut(&[u8])| match from.read(&mut buffer) {
        Ok(0) => None,
        Ok(count) => {
            seen(&buffer[..count]);
            to.write_all(&buffer[..count]).and_then(|()| to.flush()).ok().map(|()| true)
        }
        Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => Some(false),
        Err(_) => None,
    };
    while last.elapsed() < IDLE && !watch.desk.should_end.load(std::sync::atomic::Ordering::Relaxed) {
        let mut has_moved = false;
        if !has_program_ended {
            match pass(&mut program, &mut server, &mut |bytes| watch.sent(bytes)) {
                Some(moved) => has_moved |= moved,
                None => has_program_ended = true,
            }
        }
        match pass(&mut server, &mut program, &mut |bytes| watch.received(bytes)) {
            Some(moved) => has_moved |= moved,
            None => return,
        }
        if has_moved {
            last = Instant::now();
        } else {
            std::thread::sleep(Duration::from_millis(2));
        }
        // It hung up, and the server had time to finish.
        if has_program_ended && last.elapsed() > Duration::from_secs(5) {
            return;
        }
    }
}

fn is_http(bytes: &[u8]) -> bool {
    const WAYS: [&str; 9] = ["GET ", "POST ", "HEAD ", "PUT ", "DELETE ", "OPTIONS ", "PATCH ", "CONNECT ", "PROPFIND "];
    WAYS.iter().any(|way| bytes.starts_with(way.as_bytes()))
}

/// The beginning of a request, as far as it matters.
struct Asked {
    method: String,
    path: String,
    host: Option<String>,
    agent: String,
    /// Bytes that follow. None if the request does not say.
    body: Option<u64>,
    is_last: bool,
    lines: Vec<String>,
}

/// Lines after the first, as they may be shown.
fn shown(head: &str) -> Vec<String> {
    head.split("\r\n").skip(1).filter(|line| !line.is_empty()).take(100).map(mask::header).collect()
}

/// What the head of an answer says.
fn answered(head: &str) -> (String, Vec<String>) {
    let lines = shown(head);
    let kind = lines.iter().filter_map(|line| line.split_once(':')).find(|(name, _)| name.eq_ignore_ascii_case("content-type")).map(|(_, kind)| kind.split(';').next().unwrap_or_default().trim().to_owned());
    (kind.unwrap_or_default(), lines)
}

impl Asked {
    /// Needs everything up to the empty line.
    fn read(head: &[u8]) -> Option<Self> {
        let head = String::from_utf8_lossy(head);
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let mut asked = Self { method: first.next()?.to_owned(), path: first.next()?.to_owned(), host: None, agent: String::new(), body: Some(0), is_last: false, lines: shown(&head) };
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            let value = value.trim();
            match name.to_ascii_lowercase().as_str() {
                "host" => asked.host = Some(value.to_owned()),
                "user-agent" => value.clone_into(&mut asked.agent),
                "content-length" => asked.body = value.parse().ok(),
                "transfer-encoding" => asked.body = None,
                "connection" => asked.is_last = value.eq_ignore_ascii_case("close"),
                _ => {}
            }
        }
        Some(asked)
    }

    fn note(self, desk: &Desk, to: SocketAddrV4, protocol: Protocol, print: &str) -> usize {
        desk.note(protocol, to, |request| {
            let scheme = if protocol == Protocol::Https { "https" } else { "http" };
            let host = self.host.unwrap_or_else(|| if request.host.is_empty() { request.address.clone() } else { request.host.clone() });
            request.url = if self.path.contains("://") { self.path } else { format!("{scheme}://{host}{}", self.path) };
            request.host = host.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(host.clone(), |(name, _)| name.to_owned());
            (request.method, request.agent, request.asked) = (self.method, self.agent, self.lines);
            print.clone_into(&mut request.fingerprint);
        })
    }
}

fn end_of_head(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|four| four == b"\r\n\r\n").map(|at| at + 4)
}

/// Finds the requests in what passes by.
struct Watch<'a> {
    desk: &'a Desk,
    to: SocketAddrV4,
    protocol: Protocol,
    head: Vec<u8>,
    /// Bytes of a body that are still to come. None once it cannot be followed any more.
    left: Option<u64>,
    place: Option<usize>,
    has_answer: bool,
    print: String,
    nose: Nose,
}

impl<'a> Watch<'a> {
    /// `place` is for connections that are no HTTP.
    fn new(desk: &'a Desk, to: SocketAddrV4, protocol: Protocol, print: String, place: Option<usize>) -> Self {
        Self { desk, to, protocol, head: vec![], left: if place.is_some() { None } else { Some(0) }, place, has_answer: false, print, nose: Nose::default() }
    }

    fn sent(&mut self, mut bytes: &[u8]) {
        self.nose.smell(&self.desk.policy, bytes);
        while !bytes.is_empty() {
            match self.left {
                Some(0) => {
                    self.head.extend_from_slice(bytes);
                    let Some(end) = end_of_head(&self.head).filter(|_| is_http(&self.head)) else {
                        if self.head.len() > HEAD || self.head.len() >= 10 && !is_http(&self.head) {
                            self.left = None;
                            if self.place.is_none() {
                                self.place = Some(self.desk.note(if self.protocol == Protocol::Https { Protocol::Tls } else { Protocol::Tcp }, self.to, |_| {}));
                            }
                        }
                        return;
                    };
                    let used = end - (self.head.len() - bytes.len());
                    if let Some(asked) = Asked::read(&self.head[..end]) {
                        self.left = asked.body;
                        self.place = Some(asked.note(self.desk, self.to, self.protocol, &self.print));
                        self.has_answer = false;
                    }
                    self.count(end as u64);
                    self.head.clear();
                    bytes = &bytes[used..];
                }
                Some(left) => {
                    let part = left.min(bytes.len() as u64);
                    self.count(part);
                    self.left = Some(left - part);
                    bytes = &bytes[part as usize..];
                }
                None => return self.count(bytes.len() as u64),
            }
        }
    }

    fn count(&self, count: u64) {
        if let Some(place) = self.place {
            self.desk.change(place, |request| request.sent += count);
        }
    }

    fn received(&mut self, bytes: &[u8]) {
        let Some(place) = self.place else { return };
        let status = if self.has_answer { None } else { bytes.strip_prefix(b"HTTP/1.").and_then(|rest| std::str::from_utf8(rest.get(2..5)?).ok()?.parse().ok()) };
        let (kind, lines) = if status.is_some() { answered(&String::from_utf8_lossy(&bytes[..end_of_head(bytes).unwrap_or(bytes.len()).min(HEAD)])) } else { Default::default() };
        self.has_answer = true;
        self.desk.change(place, |request| {
            if status.is_some() {
                (request.kind, request.answered) = (kind, lines);
            }
            request.received += bytes.len() as u64;
            request.status = request.status.or(status);
        });
    }
}

/// Answers requests like a server that has something for everybody. Tells how many there were.
fn serve(mut stream: impl Read + Write, to: SocketAddrV4, protocol: Protocol, print: &str, desk: &Desk) -> io::Result<usize> {
    const MOST: usize = 10_000;
    let (mut bytes, mut buffer, mut nose) = (Vec::new(), vec![0; 16 << 10], Nose::default());
    for served in 0..MOST {
        let end = loop {
            if let Some(end) = end_of_head(&bytes) {
                break end;
            }
            match stream.read(&mut buffer) {
                Ok(count) if count > 0 && bytes.len() < HEAD => {
                    nose.smell(&desk.policy, &buffer[..count]);
                    bytes.extend_from_slice(&buffer[..count]);
                }
                _ => {
                    if served == 0 && !bytes.is_empty() {
                        desk.note(if protocol == Protocol::Https { Protocol::Tls } else { Protocol::Tcp }, to, |request| request.sent = bytes.len() as u64);
                        return Ok(1);
                    }
                    return Ok(served);
                }
            }
        };
        let Some(asked) = Asked::read(&bytes[..end]) else { return Ok(served) };
        let (body, is_last, is_head, path) = (asked.body, asked.is_last || asked.body.is_none(), asked.method == "HEAD", asked.path.clone());
        bytes.drain(..end);
        let host = asked.host.as_deref().map(|host| host.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(host, |(name, _)| name).to_owned()).unwrap_or_default();
        let place = asked.note(desk, to, protocol, print);
        let mut left = body.unwrap_or(0);
        let mut sent = end as u64 + left.min(bytes.len() as u64);
        let here = left.min(bytes.len() as u64);
        bytes.drain(..here as usize);
        left -= here;
        while left > 0 {
            let count = stream.read(&mut buffer)?;
            if count == 0 {
                break;
            }
            nose.smell(&desk.policy, &buffer[..count]);
            let own = left.min(count as u64);
            (left, sent) = (left - own, sent + own);
            bytes.extend_from_slice(&buffer[own as usize..count]);
        }
        let own = desk.policy.page(&host, to, &path);
        let is_real = matches!(desk.world, World::Real(_));
        let (status, kind, content) = match &own {
            Some(page) => (format!("{} {}", page.status, reason(page.status)), page.kind, page.bytes),
            None => {
                let (status, kind, content) = page(&path);
                // Windows still has to believe that it is online.
                let is_probe = matches!(content, b"Microsoft Connect Test" | b"Microsoft NCSI");
                if is_real || desk.policy.traffic.answers != Answers::Found && !is_probe { ("404 Not Found".to_owned(), "text/plain", &b"Not found"[..]) } else { (status.to_owned(), kind, content) }
            }
        };
        // Then the text says where to.
        let is_elsewhere = own.as_ref().is_some_and(|page| (300..400).contains(&page.status));
        let (to_there, content) = if is_elsewhere { (format!("Location: {}\r\n", String::from_utf8_lossy(content).chars().filter(|letter| !letter.is_control()).collect::<String>().trim()), &b""[..]) } else { (String::new(), content) };
        let mut answer = format!("HTTP/1.1 {status}\r\nServer: nginx\r\n{to_there}Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: {}\r\n\r\n", content.len(), if is_last { "close" } else { "keep-alive" }).into_bytes();
        if !is_head {
            answer.extend_from_slice(content);
        }
        stream.write_all(&answer)?;
        stream.flush()?;
        let (kind, lines) = answered(&String::from_utf8_lossy(&answer[..end_of_head(&answer).unwrap_or(0)]));
        desk.change(place, |request| {
            (request.sent, request.received, request.status) = (sent, answer.len() as u64, status[..3].parse().ok());
            (request.kind, request.answered) = (kind, lines);
            if own.is_some() {
                request.note = "Answered by you".into();
            }
        });
        if is_last {
            return Ok(served + 1);
        }
    }
    Ok(MOST)
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK", 201 => "Created", 204 => "No Content", 301 => "Moved Permanently", 302 => "Found", 304 => "Not Modified", 400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found", 429 => "Too Many Requests", 500 => "Internal Server Error", 503 => "Service Unavailable",
        _ => "Answer",
    }
}

/// Harmless contents. Programs are not handed out, because there is nothing they could be.
fn page(path: &str) -> (&'static str, &'static str, &'static [u8]) {
    const DOT: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;";
    let path = path.split(['?', '#']).next().unwrap_or_default().to_ascii_lowercase();
    let file = path.rsplit('/').next().unwrap_or_default();
    match (file, file.rsplit_once('.').map_or("", |(_, ending)| ending)) {
        // What Windows and browsers ask to find out whether they are online.
        ("connecttest.txt", _) => ("200 OK", "text/plain", b"Microsoft Connect Test"),
        ("ncsi.txt", _) => ("200 OK", "text/plain", b"Microsoft NCSI"),
        ("generate_204", _) => ("204 No Content", "text/plain", b""),
        (_, "exe" | "dll" | "msi" | "zip" | "7z" | "rar" | "cab" | "bin" | "dat" | "ps1" | "bat" | "vbs" | "js" | "jar" | "apk") => ("404 Not Found", "text/plain", b"Not found"),
        (_, "json") => ("200 OK", "application/json", b"{}"),
        (_, "txt") => ("200 OK", "text/plain", b"ok"),
        (_, "gif" | "png" | "jpg" | "jpeg" | "ico") => ("200 OK", "image/gif", DOT),
        _ => ("200 OK", "text/html", b"<!doctype html><title>Welcome</title><p>It works."),
    }
}

/// Mail and file servers speak first, and one line answers one line.
fn chat(stream: &mut (impl Read + Write), protocol: Protocol) -> io::Result<()> {
    let is_mail = protocol == Protocol::Smtp;
    stream.write_all(if is_mail { b"220 mail.example ESMTP\r\n" } else { b"220 Ready\r\n" })?;
    let (mut line, mut byte, mut is_content) = (Vec::new(), [0], false);
    while stream.read(&mut byte)? == 1 {
        line.push(byte[0]);
        if byte[0] != b'\n' && line.len() < 8192 {
            continue;
        }
        let word = String::from_utf8_lossy(&line).trim().split(' ').next().unwrap_or_default().to_ascii_uppercase();
        line.clear();
        if is_content {
            if word == "." {
                is_content = false;
                stream.write_all(b"250 OK\r\n")?;
            }
            continue;
        }
        let answer: &[u8] = match (is_mail, word.as_str()) {
            (_, "QUIT") => b"221 Bye\r\n",
            (true, "DATA") => { is_content = true; b"354 Go on\r\n" }
            (true, "AUTH") => b"235 OK\r\n",
            (true, "EHLO") => b"250-mail.example\r\n250 AUTH LOGIN PLAIN\r\n",
            (true, _) => b"250 OK\r\n",
            (false, "USER") => b"331 Password\r\n",
            (false, "PASS") => b"230 Welcome\r\n",
            (false, "PWD") => b"257 \"/\"\r\n",
            (false, "TYPE" | "CWD" | "NOOP") => b"200 OK\r\n",
            (false, _) => b"502 Not here\r\n",
        };
        stream.write_all(answer)?;
        if word == "QUIT" {
            break;
        }
    }
    Ok(())
}
