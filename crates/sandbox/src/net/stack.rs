//! Turns packets into connections. Whatever address a program asks for, it is this one that answers.

use std::{
    collections::{HashMap, VecDeque},
    io,
    net::{Ipv4Addr, SocketAddrV4, UdpSocket},
    sync::{Arc, atomic::Ordering::Relaxed},
    time::{Duration, Instant},
};

use smoltcp::{
    iface::{Config, Interface, SocketHandle, SocketSet},
    phy::{self, ChecksumCapabilities, Device, DeviceCapabilities, Medium},
    socket::tcp,
    time::{Duration as Span, Instant as Moment},
    wire::{HardwareAddress, IpAddress, IpCidr, IpListenEndpoint, IpProtocol, Ipv4Packet, Ipv4Repr, TcpPacket, UdpPacket, UdpRepr},
};

use super::{Answers, Desk, Protocol, Wire, World, names::Question, pipe::{Half, Pipe}, policy::{Dice, Meter, Nose, Way}, proxy, talk};

pub(crate) const PACKET: usize = 1500;
const MOST_CONNECTIONS: usize = 512;
const BUFFER: usize = 64 << 10;

#[derive(Default)]
struct Queues {
    inside: VecDeque<Vec<u8>>,
    outside: VecDeque<Vec<u8>>,
}

struct In(Vec<u8>);
struct Out<'a>(&'a mut VecDeque<Vec<u8>>);

impl phy::RxToken for In {
    fn consume<R, F: FnOnce(&[u8]) -> R>(self, use_it: F) -> R {
        use_it(&self.0)
    }
}

impl phy::TxToken for Out<'_> {
    fn consume<R, F: FnOnce(&mut [u8]) -> R>(self, size: usize, fill: F) -> R {
        let mut packet = vec![0; size];
        let result = fill(&mut packet);
        self.0.push_back(packet);
        result
    }
}

impl Device for Queues {
    type RxToken<'a> = In;
    type TxToken<'a> = Out<'a>;

    fn receive(&mut self, _: Moment) -> Option<(In, Out<'_>)> {
        let packet = self.inside.pop_front()?;
        Some((In(packet), Out(&mut self.outside)))
    }
    fn transmit(&mut self, _: Moment) -> Option<Out<'_>> {
        Some(Out(&mut self.outside))
    }
    fn capabilities(&self) -> DeviceCapabilities {
        let mut able = DeviceCapabilities::default();
        able.medium = Medium::Ip;
        able.max_transmission_unit = PACKET;
        able
    }
}

struct Connection {
    socket: SocketHandle,
    ends: (SocketAddrV4, SocketAddrV4),
    from_program: Arc<Half>,
    to_program: Arc<Half>,
    has_begun: bool,
    opened: Instant,
    /// The packet that says "that was all", without data, and when it last went out.
    end: Option<(Vec<u8>, Instant)>,
}

/// A program that sent something without a connection, and the socket that speaks for it outside.
struct Sender {
    socket: UdpSocket,
    place: usize,
    used: Instant,
}

/// Nobody in the machine may reach this PC or its neighbours.
fn is_public(address: Ipv4Addr) -> bool {
    let [a, b, ..] = address.octets();
    !(address.is_private() || address.is_loopback() || address.is_link_local() || address.is_multicast() || address.is_broadcast() || address.is_unspecified() || a == 0 || a >= 240 || a == 100 && (64..128).contains(&b) || a == 198 && (18..20).contains(&b))
}

fn datagram(from: SocketAddrV4, to: SocketAddrV4, data: &[u8]) -> Vec<u8> {
    let (udp, sums) = (UdpRepr { src_port: from.port(), dst_port: to.port() }, ChecksumCapabilities::default());
    let ip = Ipv4Repr { src_addr: *from.ip(), dst_addr: *to.ip(), next_header: IpProtocol::Udp, payload_len: 8 + data.len(), hop_limit: 64 };
    let mut packet = vec![0; ip.buffer_len() + ip.payload_len];
    let mut out = Ipv4Packet::new_unchecked(&mut packet);
    ip.emit(&mut out, &sums);
    udp.emit(&mut UdpPacket::new_unchecked(out.payload_mut()), &IpAddress::Ipv4(*from.ip()), &IpAddress::Ipv4(*to.ip()), data.len(), |place| place.copy_from_slice(data), &sums);
    packet
}

/// If this packet ends a connection, for whom, and the same without its data.
fn ending(packet: &[u8]) -> Option<((SocketAddrV4, SocketAddrV4), Vec<u8>)> {
    let ip = Ipv4Packet::new_checked(packet).ok().filter(|ip| ip.next_header() == IpProtocol::Tcp)?;
    let tcp = TcpPacket::new_checked(ip.payload()).ok().filter(TcpPacket::fin)?;
    let (from, to) = (ip.src_addr(), ip.dst_addr());
    let ends = (SocketAddrV4::new(to, tcp.dst_port()), SocketAddrV4::new(from, tcp.src_port()));
    let (after, size) = (tcp.seq_number() + tcp.payload().len(), usize::from(ip.header_len()) + usize::from(tcp.header_len()));
    let mut bare = packet[..size].to_vec();
    Ipv4Packet::new_unchecked(&mut bare).set_total_len(size as u16);
    let mut ip = Ipv4Packet::new_checked(&mut bare).ok()?;
    ip.fill_checksum();
    let mut tcp = TcpPacket::new_checked(ip.payload_mut()).ok()?;
    tcp.set_seq_number(after);
    tcp.fill_checksum(&IpAddress::Ipv4(from), &IpAddress::Ipv4(to));
    Some((ends, bare))
}

struct Stack<'a> {
    desk: &'a Arc<Desk>,
    queues: Queues,
    sockets: SocketSet<'static>,
    connections: Vec<Connection>,
    senders: HashMap<(SocketAddrV4, SocketAddrV4), Sender>,
    /// Datagrams that nobody answers are noted once.
    noted: HashMap<(SocketAddrV4, SocketAddrV4), usize>,
    /// From the program, and to it.
    up: Meter,
    down: Meter,
}

impl Stack<'_> {
    /// Looks at a packet of the program before the rest does.
    fn arrived(&mut self, mut packet: Vec<u8>) {
        let Ok(ip) = Ipv4Packet::new_checked(&packet) else { return };
        let (from, to) = (ip.src_addr(), ip.dst_addr());
        match ip.next_header() {
            IpProtocol::Tcp => {
                let Ok(tcp) = TcpPacket::new_checked(ip.payload()) else { return };
                let ends = (SocketAddrV4::new(from, tcp.src_port()), SocketAddrV4::new(to, tcp.dst_port()));
                if tcp.syn() && !tcp.ack() && !self.connections.iter().any(|connection| connection.ends == ends) {
                    self.open(ends);
                }
            }
            IpProtocol::Udp => {
                let Ok(udp) = UdpPacket::new_checked(ip.payload()) else { return };
                let ends = (SocketAddrV4::new(from, udp.src_port()), SocketAddrV4::new(to, udp.dst_port()));
                let data = udp.payload().to_vec();
                return self.heard(ends, &data);
            }
            _ => {}
        }
        // Windows leaves sums to the network card, and there is none.
        if let Ok(mut ip) = Ipv4Packet::new_checked(&mut packet) {
            ip.fill_checksum();
            if ip.next_header() == IpProtocol::Tcp
                && let Ok(mut tcp) = TcpPacket::new_checked(ip.payload_mut())
            {
                tcp.fill_checksum(&IpAddress::Ipv4(from), &IpAddress::Ipv4(to));
            }
        }
        self.queues.inside.push_back(packet);
    }

    fn open(&mut self, ends: (SocketAddrV4, SocketAddrV4)) {
        let (desk, name) = (self.desk, self.desk.names.lock().ok().and_then(|names| names.of(*ends.1.ip())));
        let refusal = if desk.policy.is_blocked(name.as_deref(), ends.1, Way::Tcp) {
            Some("Blocked")
        } else if matches!(desk.world, World::Real(_)) && !is_public(*ends.1.ip()) && !desk.policy.is_served(name.as_deref(), ends.1) {
            Some("Kept inside: an address of this network")
        } else {
            None
        };
        if let Some(why) = refusal {
            // Windows tries it some more times.
            self.noted.entry(ends).or_insert_with(|| desk.note(Protocol::Tcp, ends.1, |request| request.note = why.into()));
            return;
        }
        if self.connections.len() >= MOST_CONNECTIONS {
            self.desk.left_out.fetch_add(1, Relaxed);
            return;
        }
        let mut socket = tcp::Socket::new(tcp::SocketBuffer::new(vec![0; BUFFER]), tcp::SocketBuffer::new(vec![0; BUFFER]));
        socket.set_timeout(Some(Span::from_secs(120)));
        socket.set_nagle_enabled(false);
        if socket.listen(IpListenEndpoint { addr: Some(IpAddress::Ipv4(*ends.1.ip())), port: ends.1.port() }).is_ok() {
            self.connections.push(Connection { socket: self.sockets.add(socket), ends, from_program: Arc::default(), to_program: Arc::default(), has_begun: false, opened: Instant::now(), end: None });
        }
    }

    fn answer(&mut self, (program, server): (SocketAddrV4, SocketAddrV4), data: &[u8]) {
        // Larger ones would have to be cut in pieces. Programs ask again over a connection.
        if data.len() + 28 <= PACKET {
            self.down.spend(data.len() + 28);
            self.queues.outside.push_back(datagram(server, program, data));
        }
    }

    fn heard(&mut self, ends: (SocketAddrV4, SocketAddrV4), data: &[u8]) {
        let to = ends.1;
        // Greetings between PCs of a network. Windows says them all the time.
        if to.ip().is_broadcast() || to.ip().is_multicast() || matches!(to.port(), 67 | 137 | 138 | 1900 | 5355) {
            return;
        }
        let question = if to.port() == 53 { Question::read(data) } else { None };
        let place = match (&question, self.noted.get(&ends)) {
            (Some(question), _) => {
                let place = self.desk.note(Protocol::Dns, to, |request| {
                    request.host = question.name.clone();
                    request.method = question.kind_name();
                });
                self.noted.insert(ends, place);
                place
            }
            (None, Some(place)) => *place,
            (None, None) => {
                let place = self.desk.note(Protocol::Udp, to, |_| {});
                self.noted.insert(ends, place);
                place
            }
        };
        self.desk.change(place, |request| request.sent += data.len() as u64);
        self.up.spend(data.len() + 28);
        Nose::default().smell(&self.desk.policy, data);
        let (desk, policy) = (self.desk, &self.desk.policy);
        if let Some(question) = &question {
            let is_served = policy.is_name_served(&question.name);
            let is_nobody = matches!(desk.world, World::Pretend) && policy.traffic.answers == Answers::NoNames;
            if policy.is_unknown(&question.name, to) || is_nobody && !is_served {
                desk.change(place, |request| request.note = if is_nobody { "No such name" } else { "Blocked" }.into());
                return self.answer(ends, &question.refuse(data));
            }
            if is_served && matches!(desk.world, World::Real(_)) {
                let address = desk.names.lock().ok().and_then(|mut names| names.resolve(question));
                desk.change(place, |request| request.note = address.map(|address| address.to_string()).unwrap_or_default());
                return self.answer(ends, &question.answer(data, address));
            }
        } else {
            let name = desk.names.lock().ok().and_then(|names| names.of(*to.ip()));
            if policy.is_blocked(name.as_deref(), to, Way::Udp) {
                return desk.change(place, |request| request.note = "Blocked".into());
            }
        }
        match &self.desk.world {
            World::Pretend => {
                if let Some(question) = question {
                    let address = self.desk.names.lock().ok().and_then(|mut names| names.resolve(&question));
                    self.desk.change(place, |request| request.note = address.map(|address| address.to_string()).unwrap_or_default());
                    self.answer(ends, &question.answer(data, address));
                }
            }
            World::Real(outside) => {
                // Without the newer way of browsers over datagrams, they take the one that can be read.
                let goes_to = if question.is_some() { outside.resolver() } else { to };
                if to.port() == 443 || question.is_none() && !is_public(*to.ip()) {
                    return;
                }
                let outside = Arc::clone(outside);
                if outside.asks_over_connections() {
                    if question.is_none() {
                        return self.desk.change(place, |request| request.note = "The proxy only takes connections".into());
                    }
                    let (desk, data) = (Arc::clone(self.desk), data.to_vec());
                    let _ = std::thread::Builder::new().name("resolve".into()).spawn(move || match proxy::resolve(&*outside, &data) {
                        Ok(answer) => if let Ok(mut resolved) = desk.resolved.lock() { resolved.push((ends.0, ends.1, place, answer)) },
                        Err(error) => desk.change(place, |request| request.note = error.to_string()),
                    });
                    return;
                }
                if self.senders.len() < MOST_CONNECTIONS && !self.senders.contains_key(&ends)
                    && let Ok(socket) = outside.socket()
                    && socket.set_nonblocking(true).is_ok()
                {
                    self.senders.insert(ends, Sender { socket, place, used: Instant::now() });
                }
                if let Some(sender) = self.senders.get_mut(&ends) {
                    (sender.place, sender.used) = (place, Instant::now());
                    let _ = sender.socket.send_to(data, goes_to);
                }
            }
        }
    }

    /// Answers from the real internet to datagrams.
    fn listen(&mut self) {
        let mut buffer = [0; 2048];
        let mut answers = Vec::new();
        for (program, server, place, data) in self.desk.resolved.lock().map(|mut all| std::mem::take(&mut *all)).unwrap_or_default() {
            if let Ok(mut names) = self.desk.names.lock() {
                names.read(&data);
            }
            self.desk.change(place, |request| request.received += data.len() as u64);
            answers.push(((program, server), data));
        }
        for (ends, sender) in &mut self.senders {
            while let Ok((size, _)) = sender.socket.recv_from(&mut buffer) {
                let data = &buffer[..size];
                if ends.1.port() == 53 && let Ok(mut names) = self.desk.names.lock() {
                    names.read(data);
                }
                self.desk.change(sender.place, |request| request.received += size as u64);
                sender.used = Instant::now();
                answers.push((*ends, data.to_vec()));
            }
        }
        answers.iter().for_each(|(ends, data)| self.answer(*ends, data));
        self.senders.retain(|_, sender| sender.used.elapsed() < Duration::from_secs(60));
    }

    /// Remembers how connections ended, before a packet may get lost.
    fn leaves(&mut self) {
        for packet in &self.queues.outside {
            if let Some((ends, bare)) = ending(packet)
                && let Some(connection) = self.connections.iter_mut().find(|connection| connection.ends == ends)
            {
                connection.end = Some((bare, Instant::now()));
            }
        }
    }

    /// Moves bytes between the packets and the threads that talk.
    fn pump(&mut self) {
        let (sockets, desk, up, down, outside) = (&mut self.sockets, self.desk, &mut self.up, &mut self.down, &mut self.queues.outside);
        self.connections.retain_mut(|connection| {
            let socket = sockets.get_mut::<tcp::Socket>(connection.socket);
            if !connection.has_begun && socket.may_recv() {
                connection.has_begun = true;
                let pipe = Pipe { input: Arc::clone(&connection.from_program), output: Arc::clone(&connection.to_program), patience: Duration::from_secs(30) };
                let (desk, to) = (Arc::clone(desk), connection.ends.1);
                if std::thread::Builder::new().name("talk".into()).stack_size(512 << 10).spawn(move || talk::talk(pipe, to, &desk)).is_err() {
                    socket.abort();
                }
            }
            while socket.can_recv() {
                let room = connection.from_program.room().min(up.room());
                if room == 0 {
                    break;
                }
                match socket.recv(|bytes| { let count = bytes.len().min(room); connection.from_program.put(&bytes[..count]); (count, count) }) {
                    Ok(count @ 1..) => up.spend(count),
                    _ => break,
                }
            }
            if connection.has_begun && !socket.may_recv() && !socket.can_recv() {
                connection.from_program.close();
            }
            while socket.can_send() {
                let mut sent = 0;
                let room = down.room();
                let is_over = connection.to_program.drain(|bytes| { sent = socket.send_slice(&bytes[..bytes.len().min(room)]).unwrap_or(0); sent });
                down.spend(sent);
                if is_over && connection.has_begun {
                    socket.close();
                }
                if sent == 0 {
                    break;
                }
            }
            // smoltcp forgets to repeat a lost ending if older packets are confirmed several times, and the program would wait forever.
            if let Some((packet, last)) = &mut connection.end
                && last.elapsed() > Duration::from_secs(1)
                && socket.send_queue() == 0
                && matches!(socket.state(), tcp::State::FinWait1 | tcp::State::Closing | tcp::State::LastAck)
            {
                outside.push_back(packet.clone());
                *last = Instant::now();
            }
            // One whose first packet was never confirmed.
            let is_stale = !connection.has_begun && connection.opened.elapsed() > Duration::from_secs(20);
            if is_stale || connection.has_begun && matches!(socket.state(), tcp::State::Closed | tcp::State::TimeWait) {
                connection.from_program.close();
                connection.to_program.close();
                sockets.remove(connection.socket);
                return false;
            }
            true
        });
    }
}

pub(crate) fn run(mut wire: Box<dyn Wire>, own: Ipv4Addr, desk: &Arc<Desk>) -> io::Result<()> {
    let mut stack = Stack { desk, queues: Queues::default(), sockets: SocketSet::new(vec![]), connections: vec![], senders: HashMap::new(), noted: HashMap::new(), up: Meter::new(desk.policy.traffic.speed), down: Meter::new(desk.policy.traffic.speed) };
    let (delay, mut dice) = (Duration::from_millis(desk.policy.traffic.delay.into()), Dice::new(desk.policy.traffic.loss));
    let mut late: VecDeque<(Instant, Vec<u8>)> = VecDeque::new();
    let mut interface = Interface::new(Config::new(HardwareAddress::Ip), &mut stack.queues, Moment::now());
    // It is next to the program, and answers for everybody else as well.
    let gateway = Ipv4Addr::from(u32::from(own) ^ 3);
    interface.update_ip_addrs(|all| { let _ = all.push(IpCidr::new(IpAddress::Ipv4(gateway), 0)); });
    let _ = interface.routes_mut().add_default_ipv4_route(gateway);
    interface.set_any_ip(true);
    let keep = |packet: &[u8]| if let Ok(mut capture) = desk.capture.lock() { let _ = capture.packet(packet); };
    while !desk.should_end.load(Relaxed) {
        let is_quiet = stack.connections.is_empty() && stack.senders.is_empty() && late.is_empty() && !desk.policy.traffic_waits();
        let mut next = wire.receive(Duration::from_millis(if is_quiet { 50 } else { 1 }))?;
        let mut count = 0;
        while let Some(packet) = next {
            keep(&packet);
            if !dice.is_lost() {
                stack.arrived(packet);
            }
            count += 1;
            next = if count < 256 { wire.receive(Duration::ZERO)? } else { None };
        }
        stack.listen();
        interface.poll(Moment::now(), &mut stack.queues, &mut stack.sockets);
        stack.pump();
        interface.poll(Moment::now(), &mut stack.queues, &mut stack.sockets);
        stack.leaves();
        let due = Instant::now() + delay;
        late.extend(stack.queues.outside.drain(..).filter(|_| !dice.is_lost()).map(|packet| (due, packet)));
        while let Some((_, packet)) = late.pop_front_if(|(due, _)| *due <= Instant::now()) {
            keep(&packet);
            wire.send(&packet)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbours_are_out_of_reach() {
        for inside in ["10.0.0.1", "192.168.1.1", "172.20.0.1", "127.0.0.1", "169.254.1.1", "224.0.0.1", "255.255.255.255", "100.64.0.1", "0.0.0.0", "198.18.0.1", "240.0.0.1"] {
            assert!(!is_public(inside.parse().unwrap()), "{inside}");
        }
        for outside in ["1.1.1.1", "93.184.216.34", "172.15.0.1", "100.128.0.1", "198.20.0.1"] {
            assert!(is_public(outside.parse().unwrap()), "{outside}");
        }
    }
}
