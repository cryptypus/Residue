//! A small network card on one side, the network of the machine on the other.
#![allow(deprecated, reason = "the same cryptography as the app")]

use std::{
    collections::VecDeque, env, fs, io::{self, Read, Write}, net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream, UdpSocket}, path::PathBuf,
    sync::{Arc, Mutex, mpsc::{Receiver, Sender, channel}}, thread, time::{Duration, Instant},
};

use residue_sandbox::net::{Answers, Authority, Caught, Net, Outside, Policy, Protocol, Request, Server, Traffic, Wire, World};
use rustls::{ClientConfig, ClientConnection, RootCertStore, ServerConfig, ServerConnection, StreamOwned, pki_types::{PrivatePkcs8KeyDer, ServerName}};
use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet}, phy::{ChecksumCapabilities, Device, DeviceCapabilities, Medium, RxToken, TxToken}, socket::tcp, time::Instant as Moment,
    wire::{HardwareAddress, IpAddress, IpCidr, IpProtocol, Ipv4Packet, Ipv4Repr, UdpPacket, UdpRepr},
};


const OWN: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 2);

struct Cable(Sender<Vec<u8>>, Receiver<Vec<u8>>);

impl Wire for Cable {
    fn receive(&mut self, patience: Duration) -> io::Result<Option<Vec<u8>>> {
        Ok(self.1.recv_timeout(patience).ok())
    }
    fn send(&mut self, packet: &[u8]) -> io::Result<()> {
        let _ = self.0.send(packet.to_vec());
        Ok(())
    }
}

struct Card { to: Sender<Vec<u8>>, from: Receiver<Vec<u8>>, datagrams: VecDeque<Vec<u8>> }
struct In(Vec<u8>);
struct Out<'a>(&'a Sender<Vec<u8>>);
impl RxToken for In { fn consume<R, F: FnOnce(&[u8]) -> R>(self, f: F) -> R { f(&self.0) } }
impl TxToken for Out<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, size: usize, f: F) -> R {
        let mut packet = vec![0; size];
        let result = f(&mut packet);
        let _ = self.0.send(packet);
        result
    }
}
impl Device for Card {
    type RxToken<'a> = In;
    type TxToken<'a> = Out<'a>;
    fn receive(&mut self, _: Moment) -> Option<(In, Out<'_>)> {
        loop {
            let packet = self.from.try_recv().ok()?;
            if Ipv4Packet::new_checked(&packet).unwrap().next_header() == IpProtocol::Udp { self.datagrams.push_back(packet) } else { return Some((In(packet), Out(&self.to))) }
        }
    }
    fn transmit(&mut self, _: Moment) -> Option<Out<'_>> { Some(Out(&self.to)) }
    fn capabilities(&self) -> DeviceCapabilities { let mut able = DeviceCapabilities::default(); able.medium = Medium::Ip; able.max_transmission_unit = 1500; able }
}

/// A program in the machine.
struct Program { card: Card, interface: Interface, sockets: SocketSet<'static>, port: u16 }

impl Program {
    fn ask(&mut self, name: &str, kind: u16) -> Option<Ipv4Addr> {
        let mut question = vec![7, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        for part in name.split('.') { question.push(part.len() as u8); question.extend(part.bytes()); }
        question.extend([0, 0, kind as u8, 0, 1]);
        let (server, sums) = (Ipv4Addr::new(8, 8, 8, 8), ChecksumCapabilities::default());
        let ip = Ipv4Repr { src_addr: OWN, dst_addr: server, next_header: IpProtocol::Udp, payload_len: 8 + question.len(), hop_limit: 64 };
        let mut packet = vec![0; 20 + ip.payload_len];
        let mut out = Ipv4Packet::new_unchecked(&mut packet);
        ip.emit(&mut out, &sums);
        UdpRepr { src_port: 5353, dst_port: 53 }.emit(&mut UdpPacket::new_unchecked(out.payload_mut()), &IpAddress::Ipv4(OWN), &IpAddress::Ipv4(server), question.len(), |place| place.copy_from_slice(&question), &sums);
        self.card.to.send(packet).unwrap();
        let begun = Instant::now();
        while self.card.datagrams.is_empty() {
            assert!(begun.elapsed() < Duration::from_secs(5), "no answer for {name}");
            self.interface.poll(Moment::now(), &mut self.card, &mut self.sockets);
            thread::sleep(Duration::from_millis(1));
        }
        let packet = self.card.datagrams.pop_front().unwrap();
        let answer = packet[28..].to_vec();
        assert_eq!(answer[..2], [7, 7]);
        (answer[7] == 1).then(|| Ipv4Addr::from(<[u8; 4]>::try_from(&answer[answer.len() - 4..]).unwrap()))
    }

    fn connect(&mut self, to: Ipv4Addr, port: u16) -> io::Result<Call<'_>> {
        let mut socket = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; 65535]), tcp::SocketBuffer::new(vec![0; 65535]));
        self.port += 1;
        socket.connect(self.interface.context(), (IpAddress::Ipv4(to), port), self.port).unwrap();
        let socket = self.sockets.add(socket);
        let mut call = Call { program: self, socket };
        call.wait(|socket| if socket.may_send() { Some(Ok(())) } else if !socket.is_open() { Some(Err(io::ErrorKind::ConnectionRefused.into())) } else { None })?;
        Ok(call)
    }

    fn get(&mut self, to: Ipv4Addr, port: u16, request: &str) -> String {
        self.try_get(to, port, request).unwrap()
    }

    fn try_get(&mut self, to: Ipv4Addr, port: u16, request: &str) -> io::Result<String> {
        let mut call = self.connect(to, port)?;
        call.write_all(request.as_bytes())?;
        let mut answer = String::new();
        call.read_to_string(&mut answer)?;
        Ok(answer)
    }
}

struct Call<'a> { program: &'a mut Program, socket: SocketHandle }

impl Call<'_> {
    fn wait<T>(&mut self, mut ready: impl FnMut(&mut tcp::Socket) -> Option<io::Result<T>>) -> io::Result<T> {
        let begun = Instant::now();
        loop {
            let Program { card, interface, sockets, .. } = &mut *self.program;
            interface.poll(Moment::now(), card, sockets);
            if let Some(result) = ready(sockets.get_mut(self.socket)) {
                interface.poll(Moment::now(), card, sockets);
                return result;
            }
            if begun.elapsed() > Duration::from_secs(10) { return Err(io::ErrorKind::TimedOut.into()) }
            thread::sleep(Duration::from_millis(1));
        }
    }
}
impl Read for Call<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.wait(|socket| if socket.can_recv() { Some(Ok(socket.recv_slice(buffer).unwrap())) } else if !socket.may_recv() { Some(Ok(0)) } else { None })
    }
}
impl Write for Call<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.wait(|socket| if socket.can_send() { Some(Ok(socket.send_slice(bytes).unwrap())) } else if !socket.may_send() { Some(Err(io::ErrorKind::BrokenPipe.into())) } else { None })
    }
    fn flush(&mut self) -> io::Result<()> { Ok(()) }
}
impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.program.sockets.get_mut::<tcp::Socket>(self.socket).close();
        self.program.interface.poll(Moment::now(), &mut self.program.card, &mut self.program.sockets);
    }
}

struct Place { net: Net, program: Program, file: PathBuf, roots: RootCertStore }

fn place(name: &str, world: World, opens: bool) -> Place {
    limited(name, world, opens, Policy::default())
}

fn limited(name: &str, world: World, opens: bool, policy: Policy) -> Place {
    let file = env::temp_dir().join(format!("RSTest_Net_{name}_{}.pcapng", std::process::id()));
    let _ = fs::remove_file(&file);
    let ((to, inside), (outside, from)) = (channel(), channel());
    let authority = opens.then(|| Authority::new().unwrap());
    let mut roots = RootCertStore::empty();
    if let Some(authority) = &authority { roots.add(authority.certificate().to_vec().into()).unwrap(); }
    let net = Net::start(Box::new(Cable(outside, inside)), OWN, world, authority, &file, policy).unwrap();
    let mut card = Card { to, from, datagrams: VecDeque::new() };
    let mut interface = Interface::new(Config::new(HardwareAddress::Ip), &mut card, Moment::now());
    interface.update_ip_addrs(|all| all.push(IpCidr::new(IpAddress::Ipv4(OWN), 24)).unwrap());
    interface.routes_mut().add_default_ipv4_route(Ipv4Addr::new(10, 77, 0, 1)).unwrap();
    Place { net, program: Program { card, interface, sockets: SocketSet::new(vec![]), port: 49152 }, file, roots }
}

fn secure<'a>(call: Call<'a>, name: &str, roots: &RootCertStore) -> io::Result<StreamOwned<ClientConnection, Call<'a>>> {
    let config = ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_safe_default_protocol_versions().unwrap().with_root_certificates(roots.clone()).with_no_client_auth();
    let mut stream = StreamOwned::new(ClientConnection::new(Arc::new(config), ServerName::try_from(name.to_owned()).unwrap()).unwrap(), call);
    while stream.conn.is_handshaking() { stream.conn.complete_io(&mut stream.sock)?; }
    Ok(stream)
}

/// The blocks of the file: how many of each kind, and all their bytes.
fn blocks(file: &PathBuf) -> (Vec<u32>, Vec<u8>) {
    let bytes = fs::read(file).unwrap();
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (mut at, mut kinds) = (0, vec![]);
    while at < bytes.len() {
        let size = word(at + 4) as usize;
        assert_eq!(word(at + size - 4) as usize, size, "a block is damaged");
        kinds.push(word(at));
        at += size;
    }
    fs::remove_file(file).unwrap();
    (kinds, bytes)
}

fn find<'a>(requests: &'a [Request], protocol: Protocol, host: &str) -> &'a Request {
    requests.iter().find(|request| request.protocol == protocol && request.host == host).unwrap_or_else(|| panic!("{protocol:?} {host}: {requests:#?}"))
}

#[test]
fn a_pretend_internet_answers_everything() {
    let Place { net, mut program, file, roots } = place("pretend", World::Pretend, true);
    let address = program.ask("cdn.fern.example", 1).unwrap();
    assert_eq!(program.ask("CDN.fern.example", 1), Some(address), "it stays the same");
    assert_eq!(program.ask("cdn.fern.example", 28), None);
    let answer = program.get(address, 80, "GET /news?token=hunter2 HTTP/1.1\r\nHost: cdn.fern.example\r\nUser-Agent: Fern/2\r\nConnection: close\r\n\r\n");
    assert!(answer.starts_with("HTTP/1.1 200 OK") && answer.ends_with("It works."), "{answer}");
    assert!(program.get(address, 80, "GET /setup.exe HTTP/1.1\r\nHost: cdn.fern.example\r\nConnection: close\r\n\r\n").starts_with("HTTP/1.1 404"));
    // Windows believes that it is online.
    let probe = program.ask("www.msftconnecttest.com", 1).unwrap();
    assert!(program.get(probe, 80, "GET /connecttest.txt HTTP/1.1\r\nHost: www.msftconnecttest.com\r\nConnection: close\r\n\r\n").ends_with("Microsoft Connect Test"));
    // Encrypted, two requests over one connection, the second with contents.
    let mut stream = secure(program.connect(address, 443).unwrap(), "cdn.fern.example", &roots).unwrap();
    stream.write_all(b"GET /a.json HTTP/1.1\r\nHost: cdn.fern.example\r\n\r\n").unwrap();
    let mut first = [0; 512];
    let count = stream.read(&mut first).unwrap();
    assert!(String::from_utf8_lossy(&first[..count]).ends_with("{}"));
    let body = "x".repeat(100_000);
    stream.write_all(format!("POST /upload HTTP/1.1\r\nHost: cdn.fern.example\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    drop(stream);
    // One that only trusts who it knows is left alone.
    let picky = program.ask("picky.example", 1).unwrap();
    assert!(secure(program.connect(picky, 443).unwrap(), "picky.example", &RootCertStore::empty()).is_err());
    // Mail, and something nobody knows, to an address that was never asked for.
    let mut call = program.connect(Ipv4Addr::new(93, 184, 216, 34), 25).unwrap();
    let mut greeting = [0; 64];
    let count = call.read(&mut greeting).unwrap();
    assert!(greeting[..count].starts_with(b"220 "));
    call.write_all(b"QUIT\r\n").unwrap();
    let mut rest = String::new();
    call.read_to_string(&mut rest).unwrap();
    assert_eq!(rest, "221 Bye\r\n");
    drop(call);
    let mut call = program.connect(Ipv4Addr::new(93, 184, 216, 34), 4444).unwrap();
    call.write_all(b"\x01\x02RSTest_beacon").unwrap();
    drop(call);
    program.interface.poll(Moment::now(), &mut program.card, &mut program.sockets);
    thread::sleep(Duration::from_millis(4000));

    let Caught { requests, gaps, .. } = net.stop();
    assert_eq!(gaps, Vec::<String>::new());
    let get = find(&requests, Protocol::Http, "cdn.fern.example");
    assert_eq!((get.method.as_str(), get.url.as_str(), get.agent.as_str(), get.status), ("GET", "http://cdn.fern.example/news?•••", "Fern/2", Some(200)));
    let secure: Vec<_> = requests.iter().filter(|request| request.protocol == Protocol::Https).map(|request| (request.method.as_str(), request.url.as_str(), request.sent > 90_000)).collect();
    assert_eq!(secure, [("GET", "https://cdn.fern.example/a.json", false), ("POST", "https://cdn.fern.example/upload", true)]);
    assert!(find(&requests, Protocol::Tls, "picky.example").note.contains("did not accept"));
    assert_eq!(find(&requests, Protocol::Dns, "cdn.fern.example").note, address.to_string());
    assert!(requests.iter().any(|request| request.protocol == Protocol::Smtp && request.address == "93.184.216.34"));
    assert!(requests.iter().any(|request| request.protocol == Protocol::Tcp && request.port == 4444 && request.sent == 15), "{requests:#?}");
    let (kinds, bytes) = blocks(&file);
    assert_eq!(kinds[..2], [0x0a0d_0d0a, 1]);
    assert!(kinds.iter().filter(|kind| **kind == 6).count() > 100 && kinds.contains(&10), "packets and keys");
    assert!(bytes.windows(13).any(|part| part == b"RSTest_beacon"), "packets are complete");
}

/// Everything outside is this PC.
struct Local { web: u16, secure: u16, names: SocketAddrV4, asked: Mutex<Vec<SocketAddrV4>> }

impl Outside for Local {
    fn connect(&self, to: SocketAddrV4) -> io::Result<TcpStream> {
        self.asked.lock().unwrap().push(to);
        TcpStream::connect((Ipv4Addr::LOCALHOST, if to.port() == 443 { self.secure } else { self.web }))
    }
    fn socket(&self) -> io::Result<UdpSocket> { UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)) }
    fn resolver(&self) -> SocketAddrV4 { self.names }
}

fn answer(mut stream: impl Read + Write) {
    let mut bytes = vec![];
    let mut buffer = [0; 4096];
    while !bytes.windows(4).any(|four| four == b"\r\n\r\n") {
        let count = stream.read(&mut buffer).unwrap_or(0);
        if count == 0 { return }
        bytes.extend_from_slice(&buffer[..count]);
    }
    let body = "real ".repeat(40_000);
    let _ = stream.write_all(format!("HTTP/1.1 201 Created\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes());
    let _ = stream.flush();
}

fn outside() -> Arc<Local> {
    let (web, safe, names) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap(), UdpSocket::bind("127.0.0.1:0").unwrap());
    let local = Arc::new(Local { web: web.local_addr().unwrap().port(), secure: safe.local_addr().unwrap().port(), names: SocketAddrV4::new(Ipv4Addr::LOCALHOST, names.local_addr().unwrap().port()), asked: Mutex::default() });
    thread::spawn(move || web.incoming().flatten().for_each(|stream| { thread::spawn(|| answer(stream)); }));
    let own = rcgen::generate_simple_self_signed(vec!["shop.example".into()]).unwrap();
    let config = Arc::new(ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_safe_default_protocol_versions().unwrap().with_no_client_auth()
        .with_single_cert(vec![own.cert.der().clone()], PrivatePkcs8KeyDer::from(own.signing_key.serialize_der()).into()).unwrap());
    thread::spawn(move || safe.incoming().flatten().for_each(|stream| answer(StreamOwned::new(ServerConnection::new(Arc::clone(&config)).unwrap(), stream))));
    thread::spawn(move || {
        let mut buffer = [0; 512];
        while let Ok((size, from)) = names.recv_from(&mut buffer) {
            let mut reply = buffer[..size].to_vec();
            (reply[2], reply[7]) = (0x81, 1);
            reply.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
            names.send_to(&reply, from).unwrap();
        }
    });
    local
}

#[test]
fn the_real_internet_is_read_along() {
    for opens in [true, false] {
        let local = outside();
        let Place { net, mut program, file, roots } = place(if opens { "real" } else { "closed" }, World::Real(local.clone()), opens);
        let address = program.ask("shop.example", 1).unwrap();
        assert_eq!(address, Ipv4Addr::new(93, 184, 216, 34));
        let answer = program.get(address, 80, "POST /order HTTP/1.1\r\nHost: shop.example\r\nContent-Length: 5\r\n\r\nhello");
        assert!(answer.starts_with("HTTP/1.1 201") && answer.len() > 200_000, "{} bytes", answer.len());
        let trusted = if opens { roots } else { RootCertStore::empty() };
        let result = secure(program.connect(address, 443).unwrap(), "shop.example", &trusted).map(|mut stream| {
            stream.write_all(b"GET /cart HTTP/1.1\r\nHost: shop.example\r\n\r\n").unwrap();
            let mut answer = vec![];
            let _ = stream.read_to_end(&mut answer);
            answer.len() > 200_000
        });
        // Not opened means that the program sees the real certificate, which it does not trust here.
        assert_eq!(result.is_ok_and(|is_whole| is_whole), opens);
        // This PC and its neighbours stay out of reach.
        assert!(program.connect(Ipv4Addr::new(192, 168, 1, 1), 80).is_err());
        let Caught { requests, gaps, .. } = net.stop();
        assert_eq!(gaps, Vec::<String>::new());
        assert_eq!((find(&requests, Protocol::Http, "shop.example").status, find(&requests, Protocol::Http, "shop.example").method.as_str()), (Some(201), "POST"));
        if opens {
            let cart = find(&requests, Protocol::Https, "shop.example");
            assert_eq!((cart.url.as_str(), cart.status, cart.received > 200_000), ("https://shop.example/cart", Some(201), true));
        } else {
            assert_eq!(find(&requests, Protocol::Tls, "shop.example").port, 443);
        }
        assert!(requests.iter().any(|request| request.address == "192.168.1.1" && request.note.starts_with("Kept inside")));
        assert!(local.asked.lock().unwrap().iter().all(|to| *to.ip() == address), "only the public address was contacted");
        blocks(&file);
    }
}

fn rules(change: impl FnOnce(&mut Traffic)) -> Policy {
    let mut traffic = Traffic::default();
    change(&mut traffic);
    Policy::new(&traffic, &[], vec!["k7Qm2xR9vB4nT6wZ".into(), "neverSentToAnyone".into()]).unwrap()
}

fn ask(path: &str, host: &str) -> String {
    format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer hunter2\r\nConnection: close\r\n\r\n")
}

#[test]
fn what_is_blocked_stays_blocked_and_own_servers_answer() {
    let server = |address: &str, path: &str, status, text: &str| Server { address: address.into(), path: path.into(), status, text: text.into(), ..Server::default() };
    let policy = rules(|traffic| {
        traffic.block = vec!["bad.example".into(), "9.9.9.0/24".into(), ":4444".into(), "udp:123".into()];
        traffic.servers = vec![server("panel.example", "/gate*", 200, "run fern"), server("*:7777", "", 0, "hello bot"), server("moved.example", "", 302, "http://panel.example/gate")];
    });
    let Place { net, mut program, file, roots } = limited("rules", World::Pretend, true, policy);
    assert_eq!(program.ask("cdn.bad.example", 1), None);
    let good = program.ask("good.example", 1).unwrap();
    assert!(program.connect(Ipv4Addr::new(9, 9, 9, 9), 80).is_err() && program.connect(good, 4444).is_err());
    assert!(program.get(good, 80, &ask("/", "good.example")).starts_with("HTTP/1.1 200"));
    let panel = program.ask("panel.example", 1).unwrap();
    assert!(program.get(panel, 80, &ask("/gate.php?id=1", "panel.example")).ends_with("run fern"));
    assert!(program.get(panel, 80, &ask("/other", "panel.example")).ends_with("It works."));
    let moved = program.ask("moved.example", 1).unwrap();
    assert!(program.get(moved, 80, &ask("/", "moved.example")).contains("\r\nLocation: http://panel.example/gate\r\n"));
    // Encrypted as well, and what a planted file held is noticed.
    let mut stream = secure(program.connect(panel, 443).unwrap(), "panel.example", &roots).unwrap();
    stream.write_all(b"POST /gate HTTP/1.1\r\nHost: panel.example\r\nContent-Length: 24\r\nConnection: close\r\n\r\nfile=k7Qm2xR9vB4nT6wZ...").unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    assert!(answer.ends_with("run fern"), "{answer}");
    drop(stream);
    let mut call = program.connect(Ipv4Addr::new(93, 184, 216, 34), 7777).unwrap();
    let mut hello = [0; 9];
    call.read_exact(&mut hello).unwrap();
    assert_eq!(&hello, b"hello bot");
    drop(call);

    let caught = net.stop();
    assert_eq!(caught.sent, ["k7Qm2xR9vB4nT6wZ"]);
    let gate = find(&caught.requests, Protocol::Http, "panel.example");
    assert_eq!((gate.note.as_str(), gate.kind.as_str()), ("Answered by you", "text/plain"));
    assert!(gate.asked.contains(&"Authorization: •••".to_owned()) && gate.answered.iter().any(|line| line.starts_with("Content-Length")), "{gate:?}");
    assert_eq!(find(&caught.requests, Protocol::Https, "panel.example").fingerprint.len(), 32);
    assert_eq!(find(&caught.requests, Protocol::Dns, "cdn.bad.example").note, "Blocked");
    let blocked: Vec<_> = caught.requests.iter().filter(|request| request.protocol == Protocol::Tcp && request.note == "Blocked").map(|request| (request.address.as_str(), request.port)).collect();
    assert!(blocked.len() == 2 && blocked.contains(&("9.9.9.9", 80)), "{blocked:?}");
    blocks(&file);
}

#[test]
fn the_simulated_internet_can_also_say_no() {
    for (answers, name) in [(Answers::NotFound, "empty"), (Answers::NoNames, "nameless")] {
        let Place { net, mut program, file, .. } = limited(name, World::Pretend, false, rules(|traffic| traffic.answers = answers));
        match program.ask("fern.example", 1) {
            Some(address) => {
                assert!(answers == Answers::NotFound && program.get(address, 80, &ask("/", "fern.example")).starts_with("HTTP/1.1 404"));
                assert!(program.get(address, 80, &ask("/connecttest.txt", "www.msftconnecttest.com")).ends_with("Microsoft Connect Test"));
            }
            None => assert_eq!(answers, Answers::NoNames),
        }
        net.stop();
        blocks(&file);
    }
}

#[test]
fn requests_count_from_the_start_of_the_file() {
    for (was_fetched, count) in [(false, 1), (true, 2)] {
        let Place { mut net, mut program, .. } = limited(&format!("begins{count}"), World::Pretend, false, rules(|_| {}));
        program.ask("early.example", 1).unwrap();
        thread::sleep(Duration::from_millis(300));
        net.begins(was_fetched);
        program.ask("late.example", 1).unwrap();
        let requests = net.stop().requests;
        assert_eq!(requests.len(), count);
        assert!(requests.last().is_some_and(|last| last.host == "late.example" && last.time < 250_000));
    }
}

#[test]
fn a_slow_line_is_slow() {
    // 200 000 bytes with 1600 kilobits in a second take a second, and the first answer has to wait.
    let policy = rules(|traffic| (traffic.speed, traffic.delay, traffic.loss) = (1600, 100, 2));
    let Place { net, mut program, file, .. } = limited("slow", World::Real(outside()), false, policy);
    let begun = Instant::now();
    // Two of a hundred packets are lost, so a name is asked for again like everywhere else.
    let address = (0..5).find_map(|_| program.ask("shop.example", 1)).unwrap();
    assert!(begun.elapsed() >= Duration::from_millis(100));
    let begun = Instant::now();
    let answer = program.try_get(address, 80, &ask("/", "shop.example"));
    let took = begun.elapsed();
    // Only then are all packets in the file.
    net.stop();
    let answer = answer.unwrap_or_else(|error| panic!("{error} after {took:?}, see {}", file.display()));
    assert!(answer.len() > 200_000 && took > Duration::from_millis(900) && took < Duration::from_secs(9), "{} bytes in {took:?}", answer.len());
    blocks(&file);
}

/// SOCKS5 with a name and password. Connects to the place that `inner` has for everything.
fn proxy(inner: Arc<Local>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || for mut stream in listener.incoming().flatten() {
        let inner = Arc::clone(&inner);
        thread::spawn(move || {
            let mut head = [0; 3];
            stream.read_exact(&mut head).unwrap();
            assert_eq!(head, [5, 1, 2]);
            stream.write_all(&[5, 2]).unwrap();
            let mut login = [0; 10];
            stream.read_exact(&mut login).unwrap();
            assert_eq!(&login, b"\x01\x03sam\x04fern");
            stream.write_all(&[1, 0]).unwrap();
            let mut to = [0; 10];
            stream.read_exact(&mut to).unwrap();
            stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
            let (address, port) = (Ipv4Addr::new(to[4], to[5], to[6], to[7]), u16::from_be_bytes([to[8], to[9]]));
            if port == 53 {
                assert_eq!(address, Ipv4Addr::new(1, 1, 1, 1));
                let mut size = [0; 2];
                stream.read_exact(&mut size).unwrap();
                let mut reply = vec![0; u16::from_be_bytes(size).into()];
                stream.read_exact(&mut reply).unwrap();
                (reply[2], reply[7]) = (0x81, 1);
                reply.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 60, 0, 4, 93, 184, 216, 34]);
                stream.write_all(&[&(reply.len() as u16).to_be_bytes(), reply.as_slice()].concat()).unwrap();
                return;
            }
            let server = inner.connect(SocketAddrV4::new(address, port)).unwrap();
            let (mut from, mut into) = (stream.try_clone().unwrap(), server.try_clone().unwrap());
            thread::spawn(move || io::copy(&mut from, &mut into));
            let _ = io::copy(&mut &server, &mut stream);
            let _ = stream.shutdown(std::net::Shutdown::Both);
        });
    });
    port
}

struct Only(u16);
impl Outside for Only {
    fn connect(&self, to: SocketAddrV4) -> io::Result<TcpStream> {
        assert_eq!(to, "203.0.113.5:1080".parse().unwrap(), "nothing goes past the proxy");
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.0))
    }
    fn socket(&self) -> io::Result<UdpSocket> { panic!("datagrams go past the proxy") }
    fn resolver(&self) -> SocketAddrV4 { panic!("names go past the proxy") }
}

#[test]
fn a_proxy_gets_everything() {
    let port = proxy(outside());
    let policy = rules(|traffic| traffic.proxy = "sam:fern@203.0.113.5:1080".into());
    let Place { net, mut program, file, .. } = limited("proxy", World::Real(Arc::new(Only(port))), false, policy);
    let address = program.ask("shop.example", 1).unwrap();
    assert!(program.get(address, 80, &ask("/", "shop.example")).len() > 200_000);
    let requests = net.stop().requests;
    assert_eq!(find(&requests, Protocol::Http, "shop.example").status, Some(201));
    blocks(&file);
}
