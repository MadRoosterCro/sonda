//! BMW HSFZ over TCP port 6801.
//!
//! Frame: length (4 bytes, big endian) + control word (2 bytes) + payload.
//! A diagnostic payload is `[source, target, UDS bytes...]`.
//! Confirmed against a 2019 G20: this is the protocol that car answers on.

use std::io::Write;
use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::net::{self, LocalIf};
use crate::safety::check_request;
use crate::transport::{Link, TESTER};

pub const HSFZ_PORT: u16 = 6801;
/// What a connection of this kind is called, in the window and in the files.
pub const LINK_NAME: &str = "HSFZ";

const CTRL_DIAGNOSTIC: u16 = 0x0001;
const MAX_FRAME: u32 = 0x10_0000;

pub struct HsfzLink {
    stream: TcpStream,
}

impl HsfzLink {
    pub fn connect(addr: SocketAddr, local: Option<&LocalIf>) -> Result<Self> {
        Ok(HsfzLink {
            stream: net::connect(addr, local)?,
        })
    }
}

impl Link for HsfzLink {
    fn name(&self) -> &'static str {
        LINK_NAME
    }

    fn send(&mut self, target: u8, data: &[u8]) -> Result<()> {
        check_request(data)?;
        let mut frame = Vec::with_capacity(8 + data.len());
        frame.extend_from_slice(&((data.len() as u32 + 2).to_be_bytes()));
        frame.extend_from_slice(&CTRL_DIAGNOSTIC.to_be_bytes());
        frame.push(TESTER);
        frame.push(target);
        frame.extend_from_slice(data);
        self.stream
            .write_all(&frame)
            .map_err(|e| Error::Link(format!("send failed: {e}")))
    }

    fn recv(&mut self, timeout: Duration) -> Result<(u8, Vec<u8>)> {
        let deadline = Instant::now() + timeout;
        loop {
            let head = net::read_exact_until(&mut self.stream, 6, deadline)?;
            let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]);
            let control = u16::from_be_bytes([head[4], head[5]]);
            if len > MAX_FRAME {
                return Err(Error::Link("invalid frame length".into()));
            }
            // once a header arrived, give the body at least a second
            let body_deadline = deadline.max(Instant::now() + Duration::from_secs(1));
            let body = if len > 0 {
                match net::read_exact_until(&mut self.stream, len as usize, body_deadline) {
                    Err(Error::NoResponse(_)) => return Err(Error::Link("truncated frame".into())),
                    other => other?,
                }
            } else {
                Vec::new()
            };
            if control == CTRL_DIAGNOSTIC && body.len() >= 3 {
                return Ok((body[0], body[2..].to_vec()));
            }
            if (0x0040..=0x00FF).contains(&control) {
                return Err(Error::NoResponse(format!(
                    "the gateway rejected the message (control word 0x{control:02X})"
                )));
            }
            // 0x0002 is an acknowledgement, 0x0012/0x0013 are keep-alives: skip
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{Car, ENGINE};
    use std::io::Read;
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// A tiny fake gateway: acknowledges each request, then answers it.
    fn fake_car() -> (SocketAddr, mpsc::Receiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            loop {
                let mut head = [0u8; 6];
                if s.read_exact(&mut head).is_err() {
                    return;
                }
                let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
                let mut body = vec![0u8; len];
                if s.read_exact(&mut body).is_err() {
                    return;
                }
                tx.send(body[2..].to_vec()).unwrap();
                // acknowledgement (control 0x0002) echoing the request
                let mut ack = (len as u32).to_be_bytes().to_vec();
                ack.extend_from_slice(&[0x00, 0x02]);
                ack.extend_from_slice(&body);
                s.write_all(&ack).unwrap();
                // positive answer to ReadDataByIdentifier F190
                let uds = [0x62, 0xF1, 0x90, b'O', b'K'];
                let mut ans = (uds.len() as u32 + 2).to_be_bytes().to_vec();
                ans.extend_from_slice(&[0x00, 0x01, body[1], body[0]]);
                ans.extend_from_slice(&uds);
                s.write_all(&ans).unwrap();
            }
        });
        (addr, rx)
    }

    #[test]
    fn talks_to_a_fake_gateway_and_never_sends_forbidden_requests() {
        let (addr, seen) = fake_car();
        let mut car = Car::new(Box::new(HsfzLink::connect(addr, None).unwrap()));
        let t = Duration::from_secs(2);

        let reply = car.request(ENGINE, &[0x22, 0xF1, 0x90], t).unwrap();
        assert_eq!(reply.source, ENGINE);
        assert_eq!(reply.data, vec![0x62, 0xF1, 0x90, b'O', b'K']);
        assert_eq!(seen.recv().unwrap(), vec![0x22, 0xF1, 0x90]);

        assert!(matches!(
            car.request(ENGINE, &[0x14, 0xFF, 0xFF, 0xFF], t),
            Err(Error::Forbidden(_))
        ));
        assert!(matches!(
            car.request(ENGINE, &[0x2E, 0xF1, 0x90, 0x00], t),
            Err(Error::Forbidden(_))
        ));
        assert!(
            seen.try_recv().is_err(),
            "a forbidden request reached the wire"
        );
    }
}
