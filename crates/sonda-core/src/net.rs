//! Small socket helpers shared by the HSFZ and DoIP links and by discovery.

use std::io::Read;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::time::{Duration, Instant};

use socket2::{Domain, Protocol, Socket, Type};

use crate::error::{Error, Result};

/// A local network interface with a link-local (169.254.x.x) address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalIf {
    pub name: String,
    pub ip: Ipv4Addr,
    pub index: Option<u32>,
}

/// All local interfaces that have a 169.254.x.x address. The ENET cable uses one of them.
pub fn local_interfaces() -> Vec<LocalIf> {
    let mut found = Vec::new();
    if let Ok(list) = if_addrs::get_if_addrs() {
        for i in list {
            if let std::net::IpAddr::V4(ip) = i.ip() {
                if ip.is_link_local() {
                    found.push(LocalIf {
                        name: i.name.clone(),
                        ip,
                        index: i.index,
                    });
                }
            }
        }
    }
    found
}

/// Ties a socket to one interface, so traffic to 169.254.x.x leaves through the cable
/// and not through Wi-Fi. Best effort.
pub(crate) fn bind_to_interface(socket: &Socket, local: Option<&LocalIf>) {
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if let Some(index) = local
        .and_then(|l| l.index)
        .and_then(std::num::NonZeroU32::new)
    {
        let _ = socket.bind_device_by_index_v4(Some(index));
    }
    #[cfg(not(any(target_os = "macos", target_os = "ios")))]
    let _ = (socket, local);
}

/// Opens a TCP connection to the car, leaving through `local` when it is given.
pub(crate) fn connect(addr: SocketAddr, local: Option<&LocalIf>) -> Result<TcpStream> {
    let fail = |e: std::io::Error| Error::Link(format!("connecting to {addr} failed: {e}"));
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).map_err(fail)?;
    bind_to_interface(&socket, local);
    if let Some(l) = local {
        let _ = socket.bind(&SocketAddr::V4(SocketAddrV4::new(l.ip, 0)).into());
    }
    socket
        .connect_timeout(&addr.into(), Duration::from_secs(3))
        .map_err(fail)?;
    let _ = socket.set_nodelay(true);
    Ok(socket.into())
}

/// Reads exactly `n` bytes before `deadline`.
///
/// Timing out with nothing read is [`Error::NoResponse`]; timing out in the middle of
/// a frame or a closed connection is [`Error::Link`].
pub(crate) fn read_exact_until(
    stream: &mut TcpStream,
    n: usize,
    deadline: Instant,
) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    let mut got = 0;
    while got < n {
        let now = Instant::now();
        if now >= deadline {
            return Err(if got > 0 {
                Error::Link("truncated frame".into())
            } else {
                Error::NoResponse("timed out".into())
            });
        }
        let wait = (deadline - now).max(Duration::from_millis(1));
        stream
            .set_read_timeout(Some(wait))
            .map_err(|e| Error::Link(e.to_string()))?;
        match stream.read(&mut buf[got..]) {
            Ok(0) => return Err(Error::Link("the car closed the connection".into())),
            Ok(k) => got += k,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock
                        | std::io::ErrorKind::TimedOut
                        | std::io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(Error::Link(format!("read failed: {e}"))),
        }
    }
    Ok(buf)
}
