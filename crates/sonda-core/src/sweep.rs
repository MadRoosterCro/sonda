//! Sweep of a module's data identifiers: which ones it answers and with what.
//!
//! Only `ReadDataByIdentifier` and `TesterPresent` are sent, so the sweep is as
//! read-only as every other request. It tells which identifiers exist, not what
//! they mean.

use std::ops::RangeInclusive;
use std::time::Duration;

use crate::error::{nrc_name, Error, Result};
use crate::transport::Car;
use crate::uds::{hex, read_did};

/// A module refuses an unknown identifier at once, so a short wait is enough.
const SWEEP_TIMEOUT: Duration = Duration::from_millis(500);

/// After this many unanswered identifiers in a row the module is asked whether it
/// is still there.
const SILENT_LIMIT: usize = 5;

/// Refusals that mean "no such identifier here": service not supported (ISO 14229
/// NRC 0x11), sub-function not supported (0x12) and request out of range (0x31).
const NOT_THERE: [u8; 3] = [0x11, 0x12, 0x31];

/// ISO 14229 TesterPresent, which every module answers whatever its state.
const TESTER_PRESENT: [u8; 2] = [0x3E, 0x00];

/// What stands in the CSV for a value that holds the VIN when the VIN is hidden.
const HIDDEN: &str = "hidden";

/// What a module said about an identifier that it did not plainly lack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// The value bytes.
    Data(Vec<u8>),
    /// The identifier exists or may exist, but the module refused with this code.
    Refused(u8),
    /// No answer at all, also on a second try.
    Silent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub did: u16,
    pub answer: Answer,
}

fn gone(target: u8) -> Error {
    Error::NoResponse(format!("module 0x{target:02X} did not answer"))
}

fn alive(car: &mut Car, target: u8) -> Result<bool> {
    match car.request(target, &TESTER_PRESENT, SWEEP_TIMEOUT) {
        Ok(_) | Err(Error::Negative { .. }) => Ok(true),
        Err(Error::NoResponse(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// `None` when the module says the identifier is not there.
fn ask(car: &mut Car, target: u8, did: u16) -> Result<Option<Answer>> {
    match read_did(car, target, did, SWEEP_TIMEOUT) {
        Ok(data) => Ok(Some(Answer::Data(data))),
        Err(Error::Negative { nrc, .. }) if NOT_THERE.contains(&nrc) => Ok(None),
        Err(Error::Negative { nrc, .. }) => Ok(Some(Answer::Refused(nrc))),
        Err(Error::NoResponse(_)) => Ok(Some(Answer::Silent)),
        Err(e) => Err(e),
    }
}

/// A refusal does not name its identifier, so a late one would be taken for the
/// answer to the next request. After a silence the link is emptied and the same
/// identifier asked once more.
fn ask_twice(car: &mut Car, target: u8, did: u16) -> Result<Option<Answer>> {
    let first = ask(car, target, did)?;
    if first != Some(Answer::Silent) {
        return Ok(first);
    }
    car.drain(SWEEP_TIMEOUT)?;
    ask(car, target, did)
}

/// Asks `target` for every identifier in `range` and adds to `found` each one it
/// does not plainly lack. `found` keeps what was read when the sweep ends early.
/// `go_on` gets each identifier before it is read and the count so far, and stops
/// the sweep by returning `false`.
pub fn sweep(
    car: &mut Car,
    target: u8,
    range: RangeInclusive<u16>,
    found: &mut Vec<Found>,
    mut go_on: impl FnMut(u16, usize) -> bool,
) -> Result<()> {
    if !alive(car, target)? {
        return Err(gone(target));
    }
    let mut silent = 0;
    for did in range {
        if !go_on(did, found.len()) {
            return Err(Error::Stopped);
        }
        let answer = ask_twice(car, target, did)?;
        silent = match answer {
            Some(Answer::Silent) => silent + 1,
            _ => 0,
        };
        found.extend(answer.map(|answer| Found { did, answer }));
        if silent >= SILENT_LIMIT {
            if !alive(car, target)? {
                return Err(gone(target));
            }
            silent = 0;
        }
    }
    Ok(())
}

fn holds(data: &[u8], vin: &str) -> bool {
    let vin = vin.as_bytes();
    !vin.is_empty() && data.windows(vin.len()).any(|part| part == vin)
}

fn line(found: &Found, hide: Option<&str>) -> String {
    let (bytes, value, note) = match &found.answer {
        Answer::Data(data) if hide.is_some_and(|vin| holds(data, vin)) => {
            (data.len().to_string(), HIDDEN.to_string(), String::new())
        }
        Answer::Data(data) => (data.len().to_string(), hex(data), String::new()),
        Answer::Refused(nrc) => {
            let note = format!("refused 0x{nrc:02X} ({})", nrc_name(*nrc));
            (String::new(), String::new(), note)
        }
        Answer::Silent => (String::new(), String::new(), "no answer".to_string()),
    };
    format!("{:04X},{bytes},{value},{note}\n", found.did)
}

/// The sweep as CSV: identifier, number of bytes, bytes in hex, and a note for
/// what gave no value. A value that holds the VIN `hide` is not written out.
pub fn sweep_csv(found: &[Found], hide: Option<&str>) -> String {
    let lines: String = found.iter().map(|f| line(f, hide)).collect();
    format!("did,bytes,hex,note\n{lines}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::{SimLink, SIM_VIN};
    use crate::transport::{Link, ENGINE};
    use std::collections::VecDeque;

    const VIN_DID: u16 = 0xF190;
    const SECURITY_DENIED: u8 = 0x33;

    /// Answers each request with the next scripted reply; `None` is a silence.
    struct Script {
        replies: VecDeque<Option<Vec<u8>>>,
        waiting: Option<Vec<u8>>,
        sent: Vec<Vec<u8>>,
    }

    fn script(replies: Vec<Option<Vec<u8>>>) -> Car {
        Car::new(Box::new(Script {
            replies: replies.into(),
            waiting: None,
            sent: Vec::new(),
        }))
    }

    impl Link for Script {
        fn name(&self) -> &'static str {
            "script"
        }
        fn send(&mut self, _target: u8, data: &[u8]) -> Result<()> {
            self.sent.push(data.to_vec());
            match self.replies.pop_front() {
                Some(reply) => self.waiting = reply,
                None => return Err(Error::Link("gone".into())),
            }
            Ok(())
        }
        fn recv(&mut self, _timeout: Duration) -> Result<(u8, Vec<u8>)> {
            let silence = || Error::NoResponse("nothing".into());
            self.waiting.take().map(|r| (ENGINE, r)).ok_or_else(silence)
        }
    }

    fn present() -> Option<Vec<u8>> {
        Some(vec![0x7E, 0x00])
    }

    fn value(did: u16, byte: u8) -> Option<Vec<u8>> {
        Some(vec![0x62, (did >> 8) as u8, did as u8, byte])
    }

    fn refusal(nrc: u8) -> Option<Vec<u8>> {
        Some(vec![0x7F, 0x22, nrc])
    }

    fn data(did: u16, byte: u8) -> Found {
        Found {
            did,
            answer: Answer::Data(vec![byte]),
        }
    }

    #[test]
    fn keeps_what_answers_and_skips_what_is_not_there() {
        let mut car = Car::new(Box::new(SimLink::new()));
        let mut asked = Vec::new();
        let mut found = Vec::new();
        let range = VIN_DID - 1..=VIN_DID + 1;
        let note = |did, _| {
            asked.push(did);
            true
        };
        sweep(&mut car, ENGINE, range, &mut found, note).unwrap();
        assert_eq!(asked, [VIN_DID - 1, VIN_DID, VIN_DID + 1]);
        let vin = Found {
            did: VIN_DID,
            answer: Answer::Data(SIM_VIN.as_bytes().to_vec()),
        };
        assert_eq!(found, [vin]);
    }

    #[test]
    fn a_refusal_for_another_reason_is_kept_with_its_code() {
        let mut car = script(vec![present(), refusal(SECURITY_DENIED), refusal(0x31)]);
        let mut found = Vec::new();
        sweep(&mut car, ENGINE, 0x4000..=0x4001, &mut found, |_, _| true).unwrap();
        let refused = Found {
            did: 0x4000,
            answer: Answer::Refused(SECURITY_DENIED),
        };
        assert_eq!(found, [refused]);
    }

    #[test]
    fn a_silent_identifier_is_asked_again_and_then_kept_as_silent() {
        let replies = vec![
            present(),
            None,
            value(0x4000, 1),
            None,
            None,
            value(0x4002, 3),
        ];
        let mut car = script(replies);
        let mut found = Vec::new();
        sweep(&mut car, ENGINE, 0x4000..=0x4002, &mut found, |_, _| true).unwrap();
        let silent = Found {
            did: 0x4001,
            answer: Answer::Silent,
        };
        assert_eq!(found, [data(0x4000, 1), silent, data(0x4002, 3)]);
    }

    #[test]
    fn does_not_start_on_a_module_that_is_not_there() {
        let mut car = script(vec![None]);
        let mut asked = 0;
        let mut found = Vec::new();
        let count = |_, _| {
            asked += 1;
            true
        };
        let result = sweep(&mut car, ENGINE, 0..=u16::MAX, &mut found, count);
        assert!(matches!(result, Err(Error::NoResponse(_))));
        assert_eq!(asked, 0);
    }

    #[test]
    fn gives_up_when_the_module_stops_answering() {
        let mut replies = vec![present()];
        replies.extend(vec![None; 2 * SILENT_LIMIT + 1]);
        let mut car = script(replies);
        let mut found = Vec::new();
        let result = sweep(&mut car, ENGINE, 0..=u16::MAX, &mut found, |_, _| true);
        assert!(matches!(result, Err(Error::NoResponse(_))));
        assert_eq!(found.len(), SILENT_LIMIT);
    }

    #[test]
    fn goes_on_past_a_silent_stretch_while_the_module_is_there() {
        let mut replies = vec![present()];
        replies.extend(vec![None; 2 * SILENT_LIMIT]);
        replies.extend([present(), value(SILENT_LIMIT as u16, 7)]);
        let mut car = script(replies);
        let mut found = Vec::new();
        let range = 0..=SILENT_LIMIT as u16;
        sweep(&mut car, ENGINE, range, &mut found, |_, _| true).unwrap();
        assert_eq!(found.last(), Some(&data(SILENT_LIMIT as u16, 7)));
    }

    #[test]
    fn keeps_what_was_read_when_the_link_breaks_or_the_user_stops() {
        let mut car = script(vec![present(), value(0x4000, 1)]);
        let mut found = Vec::new();
        let result = sweep(&mut car, ENGINE, 0x4000..=0x4002, &mut found, |_, _| true);
        assert!(matches!(result, Err(Error::Link(_))));
        assert_eq!(found, [data(0x4000, 1)]);

        let mut car = script(vec![present(), value(0x4000, 1)]);
        let mut found = Vec::new();
        let first_only = |did, _| did == 0x4000;
        let result = sweep(&mut car, ENGINE, 0x4000..=0x4002, &mut found, first_only);
        assert_eq!(result, Err(Error::Stopped));
        assert_eq!(found, [data(0x4000, 1)]);
    }

    #[test]
    fn csv_has_one_line_per_identifier_and_hides_the_vin_when_asked() {
        let vin = Found {
            did: VIN_DID,
            answer: Answer::Data(SIM_VIN.as_bytes().to_vec()),
        };
        let refused = Found {
            did: 0x4001,
            answer: Answer::Refused(SECURITY_DENIED),
        };
        let silent = Found {
            did: 0x4002,
            answer: Answer::Silent,
        };
        let found = [data(0x4D6E, 0x1A), refused, silent, vin];
        let shown = sweep_csv(&found, None);
        let head = "did,bytes,hex,note\n4D6E,1,1a,\n\
                    4001,,,refused 0x33 (security access denied)\n4002,,,no answer\n";
        assert_eq!(
            shown,
            format!("{head}F190,17,{},\n", hex(SIM_VIN.as_bytes()))
        );
        let hidden = sweep_csv(&found, Some(SIM_VIN));
        assert_eq!(hidden, format!("{head}F190,17,hidden,\n"));
    }
}
