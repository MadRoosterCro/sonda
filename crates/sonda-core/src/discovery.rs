//! Finding the car on the local link and opening a connection to it.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

use crate::doip::{DoipLink, DOIP_PORT};
use crate::error::{Error, Result};
use crate::hsfz::{HsfzLink, HSFZ_PORT};
use crate::net::{self, LocalIf};
use crate::transport::Car;

const HSFZ_UDP_PORT: u16 = 6811;
const POLL: Duration = Duration::from_millis(40);
const DOIP_IDENT_REQUEST: [u8; 8] = [0x02, 0xFD, 0x00, 0x01, 0, 0, 0, 0];
const HSFZ_IDENT_REQUEST: [u8; 6] = [0, 0, 0, 0, 0x00, 0x11];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CarProtocol {
    Hsfz,
    Doip,
}

impl CarProtocol {
    pub fn name(self) -> &'static str {
        match self {
            CarProtocol::Hsfz => "HSFZ",
            CarProtocol::Doip => "DoIP",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Vehicle {
    pub ip: Ipv4Addr,
    pub vin: Option<String>,
    /// Protocols the car announced during discovery.
    pub protocols: Vec<CarProtocol>,
    pub local: Option<LocalIf>,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Returns `(protocol, VIN)` from a UDP identification answer.
pub(crate) fn parse_announcement(data: &[u8]) -> Option<(CarProtocol, String)> {
    if data.len() >= 27
        && (1..=3).contains(&data[0])
        && data[1] == data[0] ^ 0xFF
        && data[2..4] == [0x00, 0x04]
    {
        let vin = String::from_utf8_lossy(&data[8..25]).into_owned();
        return Some((CarProtocol::Doip, vin));
    }
    let at = find(data, b"BMWVIN")? + 6;
    let vin = data.get(at..at + 17)?;
    if vin
        .iter()
        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    {
        return Some((CarProtocol::Hsfz, String::from_utf8_lossy(vin).into_owned()));
    }
    None
}

fn udp_socket(local: Option<&LocalIf>) -> Option<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    socket.set_broadcast(true).ok()?;
    net::bind_to_interface(&socket, local);
    let ip = local.map(|l| l.ip).unwrap_or(Ipv4Addr::UNSPECIFIED);
    socket
        .bind(&SocketAddr::V4(SocketAddrV4::new(ip, 0)).into())
        .ok()?;
    socket.set_read_timeout(Some(POLL)).ok()?;
    Some(socket.into())
}

type Sockets = Vec<(UdpSocket, Option<LocalIf>)>;

/// Catches the announcement the car sends by itself after the cable is plugged in.
fn announcement_listener() -> Option<UdpSocket> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP)).ok()?;
    let _ = socket.set_reuse_address(true);
    #[cfg(unix)]
    let _ = socket.set_reuse_port(true);
    let any = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, DOIP_PORT));
    socket.bind(&any.into()).ok()?;
    socket.set_read_timeout(Some(POLL)).ok()?;
    Some(socket.into())
}

/// One sending socket per link-local interface. Returns them with their count.
fn open_sockets(interfaces: &[LocalIf]) -> (Sockets, usize) {
    let mut sockets: Sockets = if interfaces.is_empty() {
        udp_socket(None).map(|s| (s, None)).into_iter().collect()
    } else {
        let open = |l: &LocalIf| udp_socket(Some(l)).map(|s| (s, Some(l.clone())));
        interfaces.iter().filter_map(open).collect()
    };
    let senders = sockets.len();
    if let Some(listener) = announcement_listener() {
        sockets.push((listener, interfaces.first().cloned()));
    }
    (sockets, senders)
}

fn send_requests(senders: &[(UdpSocket, Option<LocalIf>)], targets: &[Ipv4Addr]) {
    for (socket, _) in senders {
        for target in targets {
            let _ = socket.send_to(&DOIP_IDENT_REQUEST, (*target, DOIP_PORT));
            let _ = socket.send_to(&HSFZ_IDENT_REQUEST, (*target, HSFZ_UDP_PORT));
        }
    }
}

/// Reads one pending answer from each socket into `found`.
fn collect(sockets: &Sockets, own: &[Ipv4Addr], found: &mut BTreeMap<Ipv4Addr, Vehicle>) {
    let mut buf = [0u8; 4096];
    for (socket, local) in sockets {
        let Ok((n, SocketAddr::V4(from))) = socket.recv_from(&mut buf) else {
            continue;
        };
        let Some((protocol, vin)) = parse_announcement(&buf[..n]) else {
            continue;
        };
        if own.contains(from.ip()) {
            continue;
        }
        let vehicle = found.entry(*from.ip()).or_insert_with(|| Vehicle {
            ip: *from.ip(),
            vin: None,
            protocols: Vec::new(),
            local: local.clone(),
        });
        if !vehicle.protocols.contains(&protocol) {
            vehicle.protocols.push(protocol);
        }
        vehicle.vin.get_or_insert(vin);
    }
}

/// Asks for cars on every link-local interface, or only at `ip` when it is set.
pub fn discover(timeout: Duration, ip: Option<Ipv4Addr>) -> Vec<Vehicle> {
    let interfaces = net::local_interfaces();
    let (sockets, senders) = open_sockets(&interfaces);
    let targets: Vec<Ipv4Addr> = match ip {
        Some(ip) => vec![ip],
        None => vec![Ipv4Addr::new(169, 254, 255, 255), Ipv4Addr::BROADCAST],
    };
    let own: Vec<Ipv4Addr> = interfaces.iter().map(|l| l.ip).collect();
    let mut found = BTreeMap::new();
    let start = Instant::now();
    let mut next_send = start;
    while start.elapsed() < timeout {
        if Instant::now() >= next_send {
            next_send = Instant::now() + Duration::from_secs(1);
            send_requests(&sockets[..senders], &targets);
        }
        collect(&sockets, &own, &mut found);
        // the other protocol gets time to answer as well
        if !found.is_empty() && start.elapsed() > Duration::from_millis(1500) {
            break;
        }
    }
    found.into_values().collect()
}

/// Which protocol to use. `Auto` tries the ones the car announced first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolChoice {
    Auto,
    Hsfz,
    Doip,
}

/// Opens a diagnostic connection to a discovered vehicle.
pub fn open(vehicle: &Vehicle, choice: ProtocolChoice) -> Result<Car> {
    let order: Vec<CarProtocol> = match choice {
        ProtocolChoice::Hsfz => vec![CarProtocol::Hsfz],
        ProtocolChoice::Doip => vec![CarProtocol::Doip],
        ProtocolChoice::Auto => {
            let mut all = vec![CarProtocol::Hsfz, CarProtocol::Doip];
            all.sort_by_key(|p| !vehicle.protocols.contains(p));
            all
        }
    };
    let mut errors = Vec::new();
    for protocol in order {
        let local = vehicle.local.as_ref();
        let result = match protocol {
            CarProtocol::Hsfz => HsfzLink::connect((vehicle.ip, HSFZ_PORT).into(), local)
                .map(|l| Car::new(Box::new(l))),
            CarProtocol::Doip => DoipLink::connect((vehicle.ip, DOIP_PORT).into(), local)
                .map(|l| Car::new(Box::new(l))),
        };
        match result {
            Ok(car) => return Ok(car),
            Err(e) => errors.push(format!("{}: {e}", protocol.name())),
        }
    }
    Err(Error::Link(errors.join(" | ")))
}

/// Finds the car and connects. With `ip` set, connects there even if discovery got no answer.
pub fn find_and_open(
    timeout: Duration,
    ip: Option<Ipv4Addr>,
    choice: ProtocolChoice,
) -> Result<(Car, Vehicle)> {
    let mut vehicles = discover(timeout, ip);
    if vehicles.is_empty() {
        let Some(ip) = ip else {
            return Err(Error::Link(
                "no car found on the network (no answer to the DoIP/HSFZ identification request)"
                    .into(),
            ));
        };
        vehicles.push(Vehicle {
            ip,
            vin: None,
            protocols: Vec::new(),
            local: net::local_interfaces().into_iter().next(),
        });
    }
    let vehicle = vehicles.remove(0);
    Ok((open(&vehicle, choice)?, vehicle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hsfz_and_doip_announcements() {
        let mut hsfz = vec![0, 0, 0, 0x32, 0, 0x11];
        hsfz.extend_from_slice(b"DIAGADR10BMWMAC001122334455BMWVINTESTVIN0123456789");
        assert_eq!(
            parse_announcement(&hsfz),
            Some((CarProtocol::Hsfz, "TESTVIN0123456789".into()))
        );

        let mut doip = vec![0x02, 0xFD, 0x00, 0x04, 0, 0, 0, 33];
        doip.extend_from_slice(b"TESTVIN0123456789");
        doip.extend_from_slice(&[0x00, 0x10, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(
            parse_announcement(&doip),
            Some((CarProtocol::Doip, "TESTVIN0123456789".into()))
        );

        assert_eq!(parse_announcement(b"hello"), None);
    }
}
