//! The way to the real internet through somebody else.

use std::{io::{self, Read, Write}, net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket}, sync::Arc, time::Duration};

use super::{Outside, policy::Proxy};

const PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct Through {
    pub(crate) inner: Arc<dyn Outside>,
    pub(crate) proxy: Proxy,
}

fn refused(why: &str) -> io::Error {
    io::Error::other(format!("The proxy {why}"))
}

/// SOCKS5, as RFC 1928 and 1929 have it.
fn ask(stream: &mut (impl Read + Write), proxy: &Proxy, to: SocketAddrV4) -> io::Result<()> {
    let way = if proxy.login.is_some() { 2 } else { 0 };
    stream.write_all(&[5, 1, way])?;
    let mut two = [0; 2];
    stream.read_exact(&mut two)?;
    if two != [5, way] {
        return Err(refused("wants another way to sign in"));
    }
    if let Some((name, password)) = &proxy.login {
        let words = [&[1, name.len() as u8], name.as_bytes(), &[password.len() as u8], password.as_bytes()].concat();
        stream.write_all(&words)?;
        stream.read_exact(&mut two)?;
        if two[1] != 0 {
            return Err(refused("did not accept the name and password"));
        }
    }
    stream.write_all(&[&[5, 1, 0, 1], to.ip().octets().as_slice(), &to.port().to_be_bytes()].concat())?;
    let mut head = [0; 4];
    stream.read_exact(&mut head)?;
    if head[1] != 0 {
        return Err(refused(match head[1] { 2 => "does not allow this", 3 | 4 => "cannot reach it", 5 => "was refused there", 6 => "waited too long", _ => "failed" }));
    }
    let more = match head[3] {
        1 => 6,
        4 => 18,
        3 => {
            let mut size = [0];
            stream.read_exact(&mut size)?;
            usize::from(size[0]) + 2
        }
        _ => return Err(refused("answered strangely")),
    };
    stream.read_exact(&mut vec![0; more])
}

impl Outside for Through {
    fn connect(&self, to: SocketAddrV4) -> io::Result<TcpStream> {
        let mut stream = self.inner.connect(self.proxy.address)?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        ask(&mut stream, &self.proxy, to)?;
        stream.set_read_timeout(None)?;
        Ok(stream)
    }

    /// Datagrams would go past it.
    fn socket(&self) -> io::Result<UdpSocket> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn resolver(&self) -> SocketAddrV4 {
        SocketAddrV4::new(Ipv4Addr::new(1, 1, 1, 1), 53)
    }

    fn asks_over_connections(&self) -> bool {
        true
    }
}

/// One question for a name, over a connection.
pub(crate) fn resolve(outside: &dyn Outside, question: &[u8]) -> io::Result<Vec<u8>> {
    let mut stream = outside.connect(outside.resolver())?;
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.write_all(&[&(question.len() as u16).to_be_bytes(), question].concat())?;
    let mut size = [0; 2];
    stream.read_exact(&mut size)?;
    let mut answer = vec![0; u16::from_be_bytes(size).into()];
    stream.read_exact(&mut answer)?;
    Ok(answer)
}
