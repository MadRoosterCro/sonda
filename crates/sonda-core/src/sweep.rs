//! Sweep of a module's data identifiers: which ones it answers and with what.
//!
//! Only `ReadDataByIdentifier` and `TesterPresent` are sent, so the sweep is as
//! read-only as every other request. It tells which identifiers exist, not what
//! they mean.

use std::collections::{BTreeMap, BTreeSet};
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
            // a comma in the name would start a new column
            let name = nrc_name(*nrc).replace(',', "");
            let note = format!("refused 0x{nrc:02X} ({name})");
            (String::new(), String::new(), note)
        }
        Answer::Silent => (String::new(), String::new(), "no answer".to_string()),
    };
    format!("{:04X},{bytes},{value},{note}\n", found.did)
}

/// The module a sweep asked and the identifiers it got through, first to last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub module: u8,
    pub from: u16,
    pub to: u16,
}

const SPAN_MARK: &str = "# ";
const HEADING: &str = "did,bytes,hex,note";

/// The sweep as CSV: a first line that says what was asked, then identifier,
/// number of bytes, bytes in hex, and a note for what gave no value. A value that
/// holds the VIN `hide` is not written out.
pub fn sweep_csv(found: &[Found], span: &Span, hide: Option<&str>) -> String {
    let Span { module, from, to } = span;
    let lines: String = found.iter().map(|f| line(f, hide)).collect();
    format!("{SPAN_MARK}module={module:02X} from={from:04X} to={to:04X}\n{HEADING}\n{lines}")
}

/// One identifier that differs between two saved sweeps. `None` means the sweep
/// asked for it and the module did not have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub did: u16,
    pub before: Option<String>,
    pub after: Option<String>,
}

struct Saved {
    span: Option<Span>,
    values: BTreeMap<u16, String>,
}

fn not_a_sweep(what: &str) -> Error {
    Error::Io(format!("not a saved sweep: {what}"))
}

/// `module=12 from=4000 to=5FFF`, or `None` when the line says something else.
fn span_of(text: &str) -> Option<Span> {
    let mut figures = text.split(' ').map(|word| {
        let (_, figure) = word.split_once('=')?;
        u16::from_str_radix(figure, 16).ok()
    });
    let module = u8::try_from(figures.next()??).ok()?;
    let (from, to) = (figures.next()??, figures.next()??);
    Some(Span { module, from, to })
}

/// Identifier and what was saved for it: the hex value, or the note when there was
/// no value.
fn value_of(line: &str) -> Option<(u16, String)> {
    let mut columns = line.splitn(4, ',');
    let did = u16::from_str_radix(columns.next()?, 16).ok()?;
    let value = columns.nth(1)?;
    let note = columns.next().unwrap_or_default();
    let kept = if value.is_empty() { note } else { value };
    Some((did, kept.to_string()))
}

fn saved(csv: &str) -> Result<Saved> {
    let mut lines = csv.lines().peekable();
    let span = lines
        .next_if(|line| line.starts_with(SPAN_MARK))
        .and_then(|line| span_of(&line[SPAN_MARK.len()..]));
    // sweeps saved before the note column have a shorter heading
    let heading = |line: &str| !line.is_empty() && HEADING.starts_with(line);
    if !lines.next().is_some_and(heading) {
        return Err(not_a_sweep("the heading is missing"));
    }
    let values = lines
        .map(|line| value_of(line).ok_or_else(|| not_a_sweep(line)))
        .collect::<Result<_>>()?;
    Ok(Saved { span, values })
}

/// The identifiers both sweeps got through. A sweep that does not say what it asked
/// does not narrow the other.
fn shared(before: Option<Span>, after: Option<Span>) -> Result<RangeInclusive<u16>> {
    let (Some(a), Some(b)) = (before, after) else {
        let one = before.or(after);
        return Ok(one.map_or(0..=u16::MAX, |span| span.from..=span.to));
    };
    if a.module != b.module {
        return Err(not_a_sweep("the two are of different modules"));
    }
    Ok(a.from.max(b.from)..=a.to.min(b.to))
}

/// What differs between two saved sweeps, among the identifiers both asked for and
/// in their order. A value hidden in either is not compared.
pub fn changes(before: &str, after: &str) -> Result<Vec<Change>> {
    let (before, after) = (saved(before)?, saved(after)?);
    let both = shared(before.span, after.span)?;
    let dids: BTreeSet<u16> = before
        .values
        .keys()
        .chain(after.values.keys())
        .copied()
        .collect();
    let change = |did: u16| Change {
        did,
        before: before.values.get(&did).cloned(),
        after: after.values.get(&did).cloned(),
    };
    let hidden = |c: &Change| [&c.before, &c.after].contains(&&Some(HIDDEN.to_string()));
    let differs = |c: &Change| c.before != c.after && !hidden(c);
    let asked = dids.into_iter().filter(|did| both.contains(did));
    Ok(asked.map(change).filter(differs).collect())
}

/// The changes as CSV: identifier, value before, value after. An empty value means
/// the module did not have the identifier.
pub fn changes_csv(changes: &[Change]) -> String {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let line = |c: &Change| format!("{:04X},{},{}\n", c.did, text(&c.before), text(&c.after));
    let lines: String = changes.iter().map(line).collect();
    format!("did,before,after\n{lines}")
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

    const SPAN: Span = Span {
        module: ENGINE,
        from: 0x4000,
        to: 0x4004,
    };

    fn change(did: u16, before: Option<&str>, after: Option<&str>) -> Change {
        Change {
            did,
            before: before.map(str::to_string),
            after: after.map(str::to_string),
        }
    }

    #[test]
    fn compares_two_saved_sweeps() {
        let before = "did,bytes,hex,note\n4000,1,0a,\n4001,1,0b,\n4002,,,no answer\n\
                      4003,1,0c,\n0F00,1,01,\n";
        let after = "did,bytes,hex\n4000,1,0a\n4001,2,0b0c\n4002,1,0d\n4004,1,0e\n0f00,1,02\n";
        let expected = [
            change(0x0F00, Some("01"), Some("02")),
            change(0x4001, Some("0b"), Some("0b0c")),
            change(0x4002, Some("no answer"), Some("0d")),
            change(0x4003, Some("0c"), None),
            change(0x4004, None, Some("0e")),
        ];
        let found = changes(before, after).unwrap();
        assert_eq!(found, expected);
        let csv = "did,before,after\n0F00,01,02\n4001,0b,0b0c\n4002,no answer,0d\n\
                   4003,0c,\n4004,,0e\n";
        assert_eq!(changes_csv(&found), csv);
    }

    #[test]
    fn compares_only_what_both_sweeps_asked_and_leaves_hidden_values_out() {
        let vin = Found {
            did: 0x4002,
            answer: Answer::Data(SIM_VIN.as_bytes().to_vec()),
        };
        let whole = [
            data(0x4000, 1),
            data(0x4001, 2),
            vin.clone(),
            data(0x4004, 4),
        ];
        let before = sweep_csv(&whole, &SPAN, None);
        // stopped after 0x4002, and with the VIN hidden
        let part = Span { to: 0x4002, ..SPAN };
        let after = sweep_csv(
            &[data(0x4000, 1), data(0x4001, 9), vin],
            &part,
            Some(SIM_VIN),
        );
        let found = changes(&before, &after).unwrap();
        assert_eq!(found, [change(0x4001, Some("02"), Some("09"))]);
    }

    #[test]
    fn refuses_what_is_not_a_sweep_or_is_of_another_module() {
        let sweep = sweep_csv(&[data(0x4000, 1)], &SPAN, None);
        let wrong = |text: &str| matches!(changes(&sweep, text), Err(Error::Io(_)));
        assert!(wrong("time,t_s,rpm\n1,2,3\n"));
        assert!(wrong("did;bytes;hex\n4000;1;0a\n"));
        assert!(wrong("did,bytes,hex,note\n4001\n"));
        assert!(wrong(""));
        assert!(wrong("\n4000,1,0a\n"));
        let gearbox = Span {
            module: 0x18,
            ..SPAN
        };
        assert!(wrong(&sweep_csv(&[data(0x4000, 1)], &gearbox, None)));
    }

    #[test]
    fn a_refusal_whose_name_has_a_comma_stays_in_one_column() {
        let busy = Found {
            did: 0x4000,
            answer: Answer::Refused(0x21),
        };
        let csv = sweep_csv(&[busy], &SPAN, None);
        assert!(csv.ends_with("4000,,,refused 0x21 (busy repeat request)\n"));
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
        let shown = sweep_csv(&found, &SPAN, None);
        let head = "# module=12 from=4000 to=4004\ndid,bytes,hex,note\n4D6E,1,1a,\n\
                    4001,,,refused 0x33 (security access denied)\n4002,,,no answer\n";
        assert_eq!(
            shown,
            format!("{head}F190,17,{},\n", hex(SIM_VIN.as_bytes()))
        );
        let hidden = sweep_csv(&found, &SPAN, Some(SIM_VIN));
        assert_eq!(hidden, format!("{head}F190,17,hidden,\n"));
    }
}
