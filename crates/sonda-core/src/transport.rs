//! The single path to the car.
//!
//! All requests go through [`Car::request`], which checks the allowlist in
//! [`crate::safety`] before anything is sent. The link implementations check it again.

use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::safety::check_request;

/// BMW diagnostic addresses (one byte).
pub const TESTER: u8 = 0xF4;
pub const FUNCTIONAL: u8 = 0xDF;
pub const ENGINE: u8 = 0x12;
pub const GEARBOX: u8 = 0x18;

/// A raw connection that carries UDS payloads to one module address and back.
pub trait Link: Send {
    fn name(&self) -> &'static str;
    fn send(&mut self, target: u8, data: &[u8]) -> Result<()>;
    /// Returns `(source address, UDS payload)` or [`Error::NoResponse`] after the timeout.
    fn recv(&mut self, timeout: Duration) -> Result<(u8, Vec<u8>)>;
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub source: u8,
    pub data: Vec<u8>,
}

pub struct Car {
    link: Box<dyn Link>,
}

/// Is this positive response really the answer to this request, and not a late old one?
fn matches(request: &[u8], reply: &[u8]) -> bool {
    if reply.is_empty() || reply[0] != request[0].wrapping_add(0x40) {
        return false;
    }
    if request[0] == 0x22 {
        return reply.len() >= 3 && request.len() >= 3 && reply[1..3] == request[1..3];
    }
    if request.len() >= 2 {
        let expected = if matches!(request[0], 0x10 | 0x3E) {
            request[1] & 0x7F
        } else {
            request[1]
        };
        return reply.len() >= 2 && reply[1] == expected;
    }
    true
}

impl Car {
    pub fn new(link: Box<dyn Link>) -> Self {
        Car { link }
    }

    pub fn link_name(&self) -> &'static str {
        self.link.name()
    }

    /// Throws away answers that come late, until nothing has come for `quiet`.
    pub fn drain(&mut self, quiet: Duration) -> Result<()> {
        loop {
            match self.link.recv(quiet) {
                Ok(_) => {}
                Err(Error::NoResponse(_)) => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }

    /// Sends one request and returns the positive response from the addressed module.
    pub fn request(&mut self, target: u8, data: &[u8], timeout: Duration) -> Result<Reply> {
        let expect = if target == FUNCTIONAL {
            None
        } else {
            Some(target)
        };
        self.request_from(target, data, timeout, expect)
    }

    /// Like [`Car::request`], but only accepts an answer from `expect` when it is set.
    pub fn request_from(
        &mut self,
        target: u8,
        data: &[u8],
        timeout: Duration,
        expect: Option<u8>,
    ) -> Result<Reply> {
        check_request(data)?; // nothing is sent if this fails
        let functional = target == FUNCTIONAL;
        self.link.send(target, data)?;
        let mut deadline = Instant::now() + timeout;
        loop {
            let now = Instant::now();
            if now >= deadline {
                return Err(Error::NoResponse(format!(
                    "module 0x{target:02X} did not answer"
                )));
            }
            let (source, reply) = self.link.recv(deadline - now)?;
            if expect.is_some_and(|e| e != source) {
                continue;
            }
            if reply.len() >= 3 && reply[0] == 0x7F && reply[1] == data[0] {
                if reply[2] == 0x78 {
                    // "response pending": keep waiting
                    deadline = Instant::now() + timeout.max(Duration::from_secs(5));
                    continue;
                }
                if functional {
                    continue;
                }
                return Err(Error::Negative {
                    sid: data[0],
                    nrc: reply[2],
                });
            }
            if matches(data, &reply) {
                return Ok(Reply {
                    source,
                    data: reply,
                });
            }
            // otherwise: a late answer to an earlier request, skip it
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    struct Fake {
        sent: Arc<Mutex<Vec<Vec<u8>>>>,
        replies: VecDeque<(u8, Vec<u8>)>,
    }

    impl Link for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn send(&mut self, _target: u8, data: &[u8]) -> Result<()> {
            self.sent.lock().unwrap().push(data.to_vec());
            Ok(())
        }
        fn recv(&mut self, _timeout: Duration) -> Result<(u8, Vec<u8>)> {
            self.replies
                .pop_front()
                .ok_or_else(|| Error::NoResponse("empty".into()))
        }
    }

    fn car(replies: Vec<(u8, Vec<u8>)>) -> (Car, Arc<Mutex<Vec<Vec<u8>>>>) {
        let sent = Arc::new(Mutex::new(Vec::new()));
        (
            Car::new(Box::new(Fake {
                sent: sent.clone(),
                replies: replies.into(),
            })),
            sent,
        )
    }

    const T: Duration = Duration::from_millis(200);

    #[test]
    fn forbidden_request_is_never_sent() {
        let (mut c, sent) = car(vec![]);
        assert!(matches!(
            c.request(ENGINE, &[0x14, 0xFF, 0xFF, 0xFF], T),
            Err(Error::Forbidden(_))
        ));
        assert!(matches!(
            c.request(ENGINE, &[0x2E, 0xF1, 0x90, 0x00], T),
            Err(Error::Forbidden(_))
        ));
        assert!(sent.lock().unwrap().is_empty());
    }

    #[test]
    fn skips_other_modules_and_late_answers() {
        let (mut c, _) = car(vec![
            (0x18, vec![0x62, 0xF1, 0x90, 0x01]), // other module
            (0x12, vec![0x62, 0xF1, 0x01, 0x02]), // late answer to another DID
            (0x12, vec![0x62, 0xF1, 0x90, 0x03]),
        ]);
        let r = c.request(ENGINE, &[0x22, 0xF1, 0x90], T).unwrap();
        assert_eq!(r.data, vec![0x62, 0xF1, 0x90, 0x03]);
    }

    #[test]
    fn waits_through_response_pending_and_reports_negative() {
        let (mut c, _) = car(vec![
            (0x12, vec![0x7F, 0x22, 0x78]),
            (0x12, vec![0x7F, 0x22, 0x31]),
        ]);
        let err = c.request(ENGINE, &[0x22, 0xF1, 0x90], T).unwrap_err();
        assert_eq!(
            err,
            Error::Negative {
                sid: 0x22,
                nrc: 0x31
            }
        );
    }
}
