//! DoIP (ISO 13400) over TCP port 13400.
//!
//! Written from the public description of the protocol and NOT yet confirmed on a real
//! car. The car this tool was developed on answers on HSFZ, which is tried as well.

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::net::{self, LocalIf};
use crate::safety::check_request;
use crate::transport::Link;

pub const DOIP_PORT: u16 = 13400;

/// What a connection of this kind is called, in the window and in the files.
pub const LINK_NAME: &str = "DoIP";

const ROUTING_REQUEST: u16 = 0x0005;
const ROUTING_RESPONSE: u16 = 0x0006;
const ALIVE_REQUEST: u16 = 0x0007;
const ALIVE_RESPONSE: u16 = 0x0008;
const DIAGNOSTIC: u16 = 0x8001;
const DIAGNOSTIC_NACK: u16 = 0x8003;
const ROUTING_OK: u8 = 0x10;
const MAX_FRAME: u32 = 0x10_0000;

/// BMW does not document the tester's logical address, so these are tried in order.
/// 0x0EF3 is the default in EdiabasLib, which is tested on real cars.
const TESTER_ADDRESSES: [u16; 5] = [0x0EF3, 0x0EF4, 0x00F4, 0x0E00, 0x0E80];

pub struct DoipLink {
    stream: TcpStream,
    tester: u16,
}

fn write_frame(stream: &mut TcpStream, kind: u16, payload: &[u8]) -> Result<()> {
    let mut frame = vec![0x02, 0xFD];
    frame.extend_from_slice(&kind.to_be_bytes());
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(payload);
    stream
        .write_all(&frame)
        .map_err(|e| Error::Link(format!("send failed: {e}")))
}

fn read_frame(stream: &mut TcpStream, deadline: Instant) -> Result<(u16, Vec<u8>)> {
    let head = net::read_exact_until(stream, 8, deadline)?;
    let kind = u16::from_be_bytes([head[2], head[3]]);
    let len = u32::from_be_bytes([head[4], head[5], head[6], head[7]]);
    if len > MAX_FRAME {
        return Err(Error::Link("invalid frame length".into()));
    }
    let body_deadline = deadline.max(Instant::now() + Duration::from_secs(1));
    let body = if len > 0 {
        match net::read_exact_until(stream, len as usize, body_deadline) {
            Err(Error::NoResponse(_)) => return Err(Error::Link("truncated frame".into())),
            other => other?,
        }
    } else {
        Vec::new()
    };
    Ok((kind, body))
}

/// Asks the gateway to accept `tester`. A refusal is `Error::NoResponse`.
fn activate(mut stream: TcpStream, tester: u16) -> Result<TcpStream> {
    let mut request = tester.to_be_bytes().to_vec();
    request.extend_from_slice(&[0x00, 0, 0, 0, 0]); // default activation, reserved
    write_frame(&mut stream, ROUTING_REQUEST, &request)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let (kind, body) = read_frame(&mut stream, deadline)?;
        if kind != ROUTING_RESPONSE || body.len() < 5 {
            continue;
        }
        if body[4] == ROUTING_OK {
            return Ok(stream);
        }
        let code = body[4];
        return Err(Error::NoResponse(format!(
            "routing activation refused for tester 0x{tester:04X} (code 0x{code:02X})"
        )));
    }
}

impl DoipLink {
    pub fn connect(addr: SocketAddr, local: Option<&LocalIf>) -> Result<Self> {
        let mut last = String::from("no tester address was accepted");
        for tester in TESTER_ADDRESSES {
            match activate(net::connect(addr, local)?, tester) {
                Ok(stream) => return Ok(DoipLink { stream, tester }),
                Err(e) => last = e.to_string(),
            }
        }
        Err(Error::Link(format!("DoIP on {addr}: {last}")))
    }
}

impl Link for DoipLink {
    fn name(&self) -> &'static str {
        LINK_NAME
    }

    fn send(&mut self, target: u8, data: &[u8]) -> Result<()> {
        check_request(data)?;
        let mut payload = self.tester.to_be_bytes().to_vec();
        payload.extend_from_slice(&(target as u16).to_be_bytes());
        payload.extend_from_slice(data);
        write_frame(&mut self.stream, DIAGNOSTIC, &payload)
    }

    fn recv(&mut self, timeout: Duration) -> Result<(u8, Vec<u8>)> {
        let deadline = Instant::now() + timeout;
        loop {
            let (kind, body) = read_frame(&mut self.stream, deadline)?;
            match kind {
                DIAGNOSTIC if body.len() >= 5 => return Ok((body[1], body[4..].to_vec())),
                DIAGNOSTIC_NACK => {
                    let code = body.get(4).copied().unwrap_or(0);
                    return Err(Error::NoResponse(format!(
                        "the gateway rejected the message (DoIP NACK 0x{code:02X})"
                    )));
                }
                ALIVE_REQUEST => {
                    // connection keep-alive of the protocol itself, not a diagnostic request
                    let tester = self.tester.to_be_bytes();
                    write_frame(&mut self.stream, ALIVE_RESPONSE, &tester)?;
                }
                _ => {} // 0x8002 acknowledgement and anything else: skip
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{Car, ENGINE};
    use std::io::Read;
    use std::net::TcpListener;

    fn read(s: &mut TcpStream) -> Option<(u16, Vec<u8>)> {
        let mut head = [0u8; 8];
        s.read_exact(&mut head).ok()?;
        let mut body = vec![0u8; u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize];
        s.read_exact(&mut body).ok()?;
        Some((u16::from_be_bytes([head[2], head[3]]), body))
    }

    #[test]
    fn retries_tester_addresses_then_reads() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut s = stream.unwrap();
                let Some((ROUTING_REQUEST, req)) = read(&mut s) else {
                    continue;
                };
                let tester = [req[0], req[1]];
                // this fake gateway only accepts tester 0x0EF4
                let code = if tester == [0x0E, 0xF4] {
                    ROUTING_OK
                } else {
                    0x00
                };
                let body = [tester[0], tester[1], 0x00, 0x10, code, 0, 0, 0, 0];
                write_frame(&mut s, ROUTING_RESPONSE, &body).unwrap();
                if code != ROUTING_OK {
                    continue;
                }
                while let Some((kind, msg)) = read(&mut s) {
                    assert_eq!(kind, DIAGNOSTIC);
                    write_frame(&mut s, ALIVE_REQUEST, &[]).unwrap();
                    let mut ans = vec![msg[2], msg[3], msg[0], msg[1]];
                    ans.extend_from_slice(&[0x62, 0xF1, 0x90, 0x2A]);
                    write_frame(&mut s, DIAGNOSTIC, &ans).unwrap();
                }
            }
        });
        let link = DoipLink::connect(addr, None).unwrap();
        assert_eq!(link.tester, 0x0EF4);
        let mut car = Car::new(Box::new(link));
        let reply = car
            .request(ENGINE, &[0x22, 0xF1, 0x90], Duration::from_secs(2))
            .unwrap();
        assert_eq!(
            (reply.source, reply.data),
            (ENGINE, vec![0x62, 0xF1, 0x90, 0x2A])
        );
    }
}
