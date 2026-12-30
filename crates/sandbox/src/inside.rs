//! What only exists in a real machine: the software network card, the certificate, and the ways to this PC.

use std::{
    env, fs, io,
    net::{Ipv4Addr, SocketAddrV4, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    time::Duration,
};

use residue_engine::Setup;
use residue_platform::{line::Phone, registry, system, tunnel::{self, Tunnel}};

use crate::{
    guest::{self, Cable, Inside},
    net::{Authority, Outside, Wire},
    words,
};

const OWN: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 2);
pub const GATE: Ipv4Addr = Ipv4Addr::new(10, 77, 0, 1);
const PATIENCE: Duration = Duration::from_secs(60);

/// True only in a machine that Residue made, or in Windows Sandbox. Everything else in here refuses to work without it.
pub fn is_machine() -> bool {
    let model = registry::text(r"HKLM\HARDWARE\DESCRIPTION\System\BIOS", "SystemProductName").unwrap_or_default();
    let is_ours = matches!(registry::look(r"HKLM\SOFTWARE\Residue\Guest"), Ok(Some(_)));
    let is_windows_sandbox = env::var("USERNAME").is_ok_and(|name| name == "WDAGUtilityAccount");
    model == "Virtual Machine" && (is_ours || is_windows_sandbox)
}

impl Wire for Tunnel {
    fn receive(&mut self, patience: Duration) -> io::Result<Option<Vec<u8>>> {
        Tunnel::receive(self, patience)
    }

    fn send(&mut self, packet: &[u8]) -> io::Result<()> {
        Tunnel::send(self, packet)
    }
}

/// The real card, past the tunnel.
struct Card {
    number: u32,
    resolver: Ipv4Addr,
}

impl Outside for Card {
    fn connect(&self, to: SocketAddrV4) -> io::Result<TcpStream> {
        tunnel::connect(to, self.number, Duration::from_secs(15))
    }

    fn socket(&self) -> io::Result<UdpSocket> {
        tunnel::datagrams(self.number)
    }

    fn resolver(&self) -> SocketAddrV4 {
        SocketAddrV4::new(self.resolver, 53)
    }
}

/// The card was only just put in. It takes a while until it has an address.
fn outside() -> io::Result<Arc<dyn Outside>> {
    const FIND: &str = r"
        $until = (Get-Date).AddSeconds(45)
        while ((Get-Date) -lt $until) {
            $way = Get-NetRoute -DestinationPrefix 0.0.0.0/0 -ErrorAction SilentlyContinue | Where-Object InterfaceAlias -ne 'Residue' | Select-Object -First 1
            if ($way) {
                $names = (Get-DnsClientServerAddress -InterfaceIndex $way.InterfaceIndex -AddressFamily IPv4).ServerAddresses | Select-Object -First 1
                if ($names) {
                    Disable-NetAdapterBinding -Name $way.InterfaceAlias -ComponentID ms_tcpip6 -ErrorAction SilentlyContinue
                    [Console]::Out.WriteLine(('{0} {1}' -f $way.InterfaceIndex, $names))
                    exit 0
                }
            }
            Start-Sleep -Milliseconds 500
        }
        throw 'The network card got no address'";
    let mut found = None;
    system::script(FIND, &[], PATIENCE, |line| found = line.split_once(' ').and_then(|(number, resolver)| Some(Card { number: number.parse().ok()?, resolver: resolver.parse().ok()? })))?;
    Ok(Arc::new(found.ok_or_else(|| io::Error::other("The network card got no address"))?))
}

fn windows(program: &str, words: &[&str]) -> io::Result<()> {
    let folder = env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    system::quietly(Command::new(format!(r"{folder}\System32\{program}.exe")).args(words), "", PATIENCE, |_| {})
}

fn cable(tools: &Path, data: &Path) -> io::Result<Cable> {
    let tunnel = Tunnel::new(&tools.join("wintun.dll"))?;
    let name = format!("name={}", tunnel::NAME);
    let (own, gate) = (OWN.to_string(), GATE.to_string());
    windows("netsh", &["interface", "ipv4", "set", "address", &name, "static", &own, "255.255.255.252", &gate, "1"])?;
    windows("netsh", &["interface", "ipv4", "set", "interface", tunnel::NAME, "metric=1"])?;
    windows("netsh", &["interface", "ipv4", "set", "dnsservers", &name, "static", &gate, "primary", "validate=no"])?;
    let authority = Authority::new()?;
    let file = data.join("authority.cer");
    fs::write(&file, authority.certificate())?;
    // Only the machine trusts it, and its key never leaves this process.
    windows("certutil", &["-f", "-addstore", "Root", &file.to_string_lossy()])?;
    let list = data.join("authority.crl");
    fs::write(&list, authority.taken_back()?)?;
    windows("certutil", &["-f", "-addstore", "CA", &list.to_string_lossy()])?;
    Ok(Cable { wire: Box::new(tunnel), own: OWN, authority: Some(authority), outside })
}

/// Serves this PC until the machine is thrown away. `folder` is shared with it, if there is no other way.
pub fn run(folder: Option<&Path>) -> io::Result<()> {
    if !is_machine() {
        return Err(io::Error::other("This only works inside the sandbox"));
    }
    let tools = env::current_exe()?.parent().map(Path::to_owned).unwrap_or_default();
    let home = env::var_os("USERPROFILE").map(PathBuf::from).ok_or_else(|| io::Error::other("There is no user"))?;
    let mut setup = Setup::for_this_pc().ok_or_else(|| io::Error::other("There is no user"))?;
    setup.only_tests = false;
    setup.folders = residue_platform::files::roots_of_a_machine();
    fs::create_dir_all(&setup.data)?;
    let cable = cable(&tools, &setup.data).map_err(|error| error.to_string());
    if folder.is_none() {
        // After its first start Windows sets up its own apps for a while. That would end up in every run.
        system::wait_for_calm(Duration::from_secs(60), Duration::from_secs(15 * 60));
    }
    let before = guest::prepare(&setup)?;
    let inside = Inside { setup, probes: tools, files: home.join("Downloads"), home, is_machine: true, cable: Mutex::new(cable) };
    if let Some(folder) = folder {
        let (ears, mouth) = words::over_folder(folder, false, Duration::from_secs(3600))?;
        let result = guest::serve(ears, mouth, &inside, &before);
        // Then its window closes on this PC as well.
        windows("shutdown", &["/s", "/t", "0"])?;
        return result;
    }
    loop {
        // It is made anew all the time: the machine is put back to an earlier moment, and a line from then may be dead.
        let Some(call) = Phone::new().and_then(|phone| phone.wait(Duration::from_secs(5))).ok().flatten() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let (ears, mouth) = words::over_stream(call)?;
        // Somebody who only wanted to know if we are there hangs up again.
        let _ = guest::serve(ears, mouth, &inside, &before);
    }
}
