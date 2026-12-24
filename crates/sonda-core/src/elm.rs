//! An ELM327-compatible OBD adapter as the path to the car.
//!
//! The adapter is a serial device that takes text commands and prints what it hears
//! on the car's diagnostic CAN bus. BMW addresses a module there by a byte in front
//! of the data: a request goes out under the identifier `0x6F1` with the module's
//! address first, and the module answers under `0x600` plus its own address with the
//! tester's address `0xF1` first. The adapter is set up for that with the commands
//! its datasheet gives for this kind of addressing, and it answers a module's first
//! frame by itself so that the rest of a long answer follows.
//!
//! A request goes out as one frame, so it holds at most six bytes. Every request
//! Sonda makes is that short. The adapter listens for as long as the caller waits,
//! up to about a second, and takes the next request only after that, so reading
//! through it is slow. Not tried on a car or on a real adapter yet.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::safety::check_request;
use crate::transport::{Link, ENGINE, FUNCTIONAL};

/// The tester's address on the diagnostic CAN bus, as the adapter's datasheet and
/// BMW's addressing have it. It is not the address used over the ENET cable.
/// What a connection through the adapter is called, in the window and in the files.
pub const LINK_NAME: &str = "ELM327";

const CAN_TESTER: u8 = 0xF1;
/// A module answers under this identifier plus its address.
const REPLY_BASE: u16 = 0x600;
const REPLY_MASK: u16 = 0x700;
/// With the module's address and the frame's own first byte, six bytes are left.
const MAX_REQUEST: usize = 6;
/// A reset takes about a second; any other command answers at once.
const COMMAND_WAIT: Duration = Duration::from_secs(3);
/// The adapter listens a while after an answer before it takes the next command.
const PROMPT_WAIT: Duration = Duration::from_secs(2);
/// What is still on the line from before is read until nothing comes for this long,
/// at most this many times: a device that never stops talking is no adapter.
const QUIET: Duration = Duration::from_millis(200);
const QUIET_TRIES: usize = 50;
/// No command of the adapter answers with more lines than this.
const MAX_LINES: usize = 16;
/// The adapter counts its wait for an answer in steps of this many milliseconds,
/// in one byte.
const WAIT_STEP_MS: u128 = 4;
const PROMPT: u8 = b'>';
const LINE_END: u8 = b'\r';

/// Echo, line feeds and spaces off, identifiers shown, long frames allowed, and a
/// wait for answers that does not adapt by itself; then a
/// CAN bus of 500 kbit/s with 11-bit identifiers as the user-defined protocol,
/// without the adapter's own start-up check; then the tester's identifier for
/// requests and for the answer that lets a long reply go on.
const SETUP: [&str; 11] = [
    "ATE0",
    "ATL0",
    "ATS0",
    "ATH1",
    "ATAL",
    "ATAT0",
    "ATPBC101",
    "ATSPB",
    "ATBI",
    "ATSH6F1",
    "ATFCSH6F1",
];

/// What the adapter says, as its datasheet lists it, when the connection is of no
/// use any more.
const FAILURES: [&str; 4] = ["UNABLE TO CONNECT", "BUS ERROR", "FB ERROR", "LV RESET"];
/// What it says when only the answer to this request is lost: nobody took the
/// frame, as with the ignition off, or what came was damaged or too much at once.
const LOSSES: [&str; 5] = [
    "CAN ERROR",
    "RX ERROR",
    "DATA ERROR",
    "BUFFER FULL",
    "BUS BUSY",
];
/// What a module is told when its long answer may go on: every frame without
/// asking again, ten milliseconds apart. A frame printed at 38400 baud takes about
/// six, and the adapter's buffer is small.
const GO_ON: &str = "30000A";

/// The serial device the adapter is behind.
pub trait Port: Send {
    fn write(&mut self, bytes: &[u8]) -> Result<()>;
    /// What arrived, or nothing when `wait` passed without a byte.
    fn read(&mut self, wait: Duration) -> Result<Vec<u8>>;
}

/// One thing the adapter printed.
enum Said {
    Line(String),
    /// It is ready for the next command.
    Prompt,
}

/// A long answer that is still arriving.
struct Arriving {
    source: u8,
    length: usize,
    data: Vec<u8>,
}

pub struct ElmLink {
    port: Box<dyn Port>,
    unread: Vec<u8>,
    ready: bool,
    target: Option<u8>,
    /// A request that is written when the caller says how long it waits.
    asked: Option<String>,
    /// The adapter's wait for an answer, in its own steps, once set.
    wait: Option<u8>,
    arriving: Option<Arriving>,
    whole: VecDeque<(u8, Vec<u8>)>,
}

fn link(text: impl Into<String>) -> Error {
    Error::Link(text.into())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect()
}

/// The identifier and the bytes of a frame printed as `612F1037F2231`.
fn frame(line: &str) -> Option<(u16, Vec<u8>)> {
    let digits = line.as_bytes();
    if digits.len() < 5 || digits.len().is_multiple_of(2) || !line.is_ascii() {
        return None;
    }
    let id = u16::from_str_radix(&line[..3], 16).ok()?;
    let pairs = digits[3..].chunks(2);
    let byte = |pair: &[u8]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    Some((id, pairs.map(byte).collect::<Option<Vec<u8>>>()?))
}

impl ElmLink {
    /// Resets the adapter behind `port` and sets it up for BMW's addressing.
    pub fn open(port: Box<dyn Port>) -> Result<Self> {
        let mut elm = ElmLink {
            port,
            unread: Vec::new(),
            ready: true,
            target: None,
            asked: None,
            wait: None,
            arriving: None,
            whole: VecDeque::new(),
        };
        elm.hush()?;
        let greeting = elm.command("ATZ")?;
        if !greeting.iter().any(|line| line.contains("ELM327")) {
            return Err(link("the device is not an ELM327-compatible adapter"));
        }
        for command in SETUP {
            elm.accepted(command)?;
        }
        Ok(elm)
    }

    /// Ends whatever the device was doing and drops what it had still to say.
    fn hush(&mut self) -> Result<()> {
        self.port.write(&[LINE_END])?;
        for _ in 0..QUIET_TRIES {
            if self.port.read(QUIET)?.is_empty() {
                return Ok(());
            }
        }
        Err(link("the device never stops talking; it is no adapter"))
    }

    /// The next thing the adapter printed, or nothing when `until` came first.
    fn said(&mut self, until: Instant) -> Result<Option<Said>> {
        loop {
            // a device that keeps printing must not outlast the wait
            if Instant::now() >= until {
                return Ok(None);
            }
            // the datasheet says to ignore null bytes
            self.unread.retain(|byte| *byte != 0);
            if self.unread.first() == Some(&PROMPT) {
                self.unread.remove(0);
                return Ok(Some(Said::Prompt));
            }
            let end = self
                .unread
                .iter()
                .position(|b| [LINE_END, PROMPT].contains(b));
            if let Some(end) = end {
                let line: Vec<u8> = self.unread.drain(..end).collect();
                if self.unread.first() == Some(&LINE_END) {
                    self.unread.remove(0);
                }
                let text = String::from_utf8_lossy(&line).trim().to_string();
                if !text.is_empty() {
                    return Ok(Some(Said::Line(text)));
                }
                continue;
            }
            let left = until.saturating_duration_since(Instant::now());
            let more = self.port.read(left)?;
            self.unread.extend(more);
        }
    }

    /// Waits until the adapter takes a command, dropping what it still prints.
    fn until_ready(&mut self) -> Result<()> {
        let until = Instant::now() + PROMPT_WAIT;
        while !self.ready {
            match self.said(until)? {
                Some(Said::Prompt) => self.ready = true,
                Some(Said::Line(_)) => {}
                None => return Err(link("the adapter does not take commands")),
            }
        }
        Ok(())
    }

    fn write(&mut self, text: &str) -> Result<()> {
        self.until_ready()?;
        self.ready = false;
        self.port.write(text.as_bytes())?;
        self.port.write(&[LINE_END])
    }

    /// Sends a command of the adapter's own and returns the lines of its answer.
    fn command(&mut self, text: &str) -> Result<Vec<String>> {
        self.write(text)?;
        let until = Instant::now() + COMMAND_WAIT;
        let mut lines = Vec::new();
        loop {
            match self.said(until)? {
                Some(Said::Line(_)) if lines.len() == MAX_LINES => {
                    return Err(link(format!("the device answers {text} without end")));
                }
                Some(Said::Line(line)) => lines.push(line),
                Some(Said::Prompt) => break,
                None => return Err(link(format!("the adapter did not answer {text}"))),
            }
        }
        self.ready = true;
        Ok(lines)
    }

    /// A setting the adapter must take. A clone that lacks it cannot be used.
    fn accepted(&mut self, command: &str) -> Result<()> {
        let lines = self.command(command)?;
        match lines.iter().any(|line| line.ends_with("OK")) {
            true => Ok(()),
            false => Err(link(format!("the adapter does not know {command}"))),
        }
    }

    /// Has the adapter wait for an answer as long as the caller does, as far as its
    /// one byte reaches.
    fn patience(&mut self, timeout: Duration) -> Result<()> {
        let steps = timeout.as_millis().div_ceil(WAIT_STEP_MS).clamp(1, 0xFF) as u8;
        if self.wait != Some(steps) {
            self.wait = None;
            self.accepted(&format!("ATST{steps:02X}"))?;
            self.wait = Some(steps);
        }
        Ok(())
    }

    /// Turns the adapter to one module: what it hears, whom it addresses, and what
    /// it answers that module's first frame with. A request to every module at once
    /// hears all of them, and its long answer is let go on for the engine, which is
    /// the module Sonda asks that way.
    fn aim(&mut self, target: u8) -> Result<()> {
        if self.target == Some(target) {
            return Ok(());
        }
        self.target = None;
        let answering = if target == FUNCTIONAL { ENGINE } else { target };
        self.accepted(&format!("ATFCSD{answering:02X}{GO_ON}"))?;
        self.accepted("ATFCSM1")?;
        if target == FUNCTIONAL {
            self.accepted("ATCF600")?;
            self.accepted("ATCM700")?;
        } else {
            self.accepted(&format!("ATCRA6{target:02X}"))?;
        }
        self.accepted(&format!("ATCEA{target:02X}"))?;
        self.target = Some(target);
        Ok(())
    }

    /// Takes in one frame a module sent. A whole answer goes to `whole`.
    fn heard(&mut self, id: u16, bytes: &[u8]) {
        let ours = id & REPLY_MASK == REPLY_BASE && bytes.first() == Some(&CAN_TESTER);
        let (Some(&kind), true) = (bytes.get(1), ours) else {
            return;
        };
        let source = (id & 0xFF) as u8;
        let rest = &bytes[2..];
        match kind >> 4 {
            0 => {
                let length = usize::from(kind & 0x0F);
                if (1..=rest.len()).contains(&length) {
                    self.whole.push_back((source, rest[..length].to_vec()));
                }
            }
            1 if !rest.is_empty() => {
                let length = usize::from(kind & 0x0F) << 8 | usize::from(rest[0]);
                let data = rest[1..].to_vec();
                self.arriving = Some(Arriving {
                    source,
                    length,
                    data,
                });
            }
            2 => self.followed(source, rest),
            _ => {}
        }
    }

    /// A later frame of a long answer.
    fn followed(&mut self, source: u8, rest: &[u8]) {
        if self
            .arriving
            .as_ref()
            .is_none_or(|long| long.source != source)
        {
            return;
        }
        let Some(mut long) = self.arriving.take() else {
            return;
        };
        long.data.extend_from_slice(rest);
        if long.data.len() < long.length {
            self.arriving = Some(long);
            return;
        }
        long.data.truncate(long.length);
        self.whole.push_back((source, long.data));
    }

    /// What a line the adapter printed after a request means.
    fn line(&mut self, line: &str) -> Result<()> {
        let failed = FAILURES.iter().any(|said| line.contains(said));
        if failed || line.starts_with("ERR") || line == "?" {
            return Err(link(format!("the adapter says: {line}")));
        }
        if LOSSES.iter().any(|said| line.contains(said)) {
            // what came of this answer cannot be trusted
            self.arriving = None;
            self.whole.clear();
            return Ok(());
        }
        if let Some((id, bytes)) = frame(line) {
            self.heard(id, &bytes);
        }
        Ok(())
    }
}

impl Link for ElmLink {
    fn name(&self) -> &'static str {
        LINK_NAME
    }

    fn send(&mut self, target: u8, data: &[u8]) -> Result<()> {
        check_request(data)?;
        if data.len() > MAX_REQUEST {
            return Err(Error::Forbidden(format!(
                "a request of {} bytes does not fit one frame of the adapter",
                data.len()
            )));
        }
        self.aim(target)?;
        self.arriving = None;
        self.whole.clear();
        // written when the wait for its answer is known
        self.asked = Some(hex(data));
        Ok(())
    }

    fn recv(&mut self, timeout: Duration) -> Result<(u8, Vec<u8>)> {
        if let Some(request) = self.asked.take() {
            self.patience(timeout)?;
            self.write(&request)?;
        }
        let until = Instant::now() + timeout;
        loop {
            if let Some(answer) = self.whole.pop_front() {
                return Ok(answer);
            }
            // once it is ready again, nothing more comes for this request
            let said = if self.ready { None } else { self.said(until)? };
            match said {
                Some(Said::Line(line)) => self.line(&line)?,
                Some(Said::Prompt) => self.ready = true,
                None => return Err(Error::NoResponse("the adapter heard no answer".into())),
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use crate::sim::SimLink;
    use std::sync::{Arc, Mutex};

    /// What a made-up adapter lacks or does wrong.
    #[derive(Clone, Copy, PartialEq)]
    pub enum Flaw {
        None,
        /// It is some other serial device.
        NotElm,
        /// A clone that does not know the command for BMW's addressing.
        NoAddressing,
        /// It loses the bus on the first request.
        BusFails,
        /// Nobody on the bus takes its frames, as with the ignition off.
        NoAnswerOnBus,
        /// Some other device that prints lines all the time.
        NeverQuiet,
        /// It answers its reset with lines that never end in a prompt.
        EndlessAnswer,
        /// After a request it prints the talk of others on the bus without end.
        Chatters,
    }

    /// A made-up adapter in front of the simulated car. It keeps the settings it
    /// was given and answers the way the datasheet describes.
    pub struct FakeAdapter {
        car: SimLink,
        flaw: Flaw,
        out: Vec<u8>,
        target: Option<u8>,
        hears: Option<u8>,
        typed: String,
        asked: bool,
        /// Every line it was sent, shared so a test can read it afterwards.
        pub commands: Arc<Mutex<Vec<String>>>,
    }

    impl FakeAdapter {
        /// What is still on the line from an earlier use of the adapter.
        pub fn left_over(mut self, text: &str) -> Self {
            self.out.extend(text.bytes());
            self
        }

        pub fn new(flaw: Flaw) -> Self {
            FakeAdapter {
                car: SimLink::new(),
                flaw,
                out: Vec::new(),
                target: None,
                hears: None,
                typed: String::new(),
                asked: false,
                commands: Arc::default(),
            }
        }

        fn say(&mut self, lines: &[String]) {
            for line in lines {
                self.out.extend(line.bytes());
                self.out.push(LINE_END);
            }
            self.out.extend([LINE_END, PROMPT]);
        }

        fn setting(&mut self, command: &str) -> String {
            let byte = |text: &str| u8::from_str_radix(text, 16).ok();
            match command {
                "ATZ" if self.flaw == Flaw::NotElm => return "MODEM READY".into(),
                "ATZ" if self.flaw == Flaw::EndlessAnswer => return "line\r".repeat(64),
                "ATZ" => return "ELM327 v1.5".into(),
                "ATCF600" => self.hears = None,
                _ if command.starts_with("ATCEA") => {
                    if self.flaw == Flaw::NoAddressing {
                        return "?".into();
                    }
                    self.target = byte(&command[5..]);
                }
                _ if command.starts_with("ATCRA6") => self.hears = byte(&command[6..]),
                _ => {}
            }
            "OK".into()
        }

        // The frames of one answer, as the adapter prints them with identifiers on.
        fn frames(source: u8, data: &[u8]) -> Vec<String> {
            let head = format!("6{source:02X}F1");
            if data.len() <= 6 {
                return vec![format!("{head}{:02X}{}", data.len(), hex(data))];
            }
            let first = format!("{head}1{:03X}{}", data.len(), hex(&data[..5]));
            let rest = data[5..].chunks(6).enumerate();
            let later = rest.map(|(n, part)| format!("{head}2{:X}{}", (n + 1) % 16, hex(part)));
            std::iter::once(first).chain(later).collect()
        }

        fn request(&mut self, text: &str) -> Vec<String> {
            match self.flaw {
                Flaw::BusFails => return vec!["BUS ERROR".into()],
                Flaw::NoAnswerOnBus => return vec!["CAN ERROR".into()],
                _ => {}
            }
            let digits = text.as_bytes().chunks(2);
            let data: Option<Vec<u8>> = digits
                .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
                .collect();
            let (Some(data), Some(target)) = (data, self.target) else {
                return vec!["?".into()];
            };
            let mut lines = Vec::new();
            if self.car.send(target, &data).is_ok() {
                let heard = |source: &u8| self.hears.is_none_or(|one| one == *source);
                let replies = std::iter::from_fn(|| self.car.recv(Duration::ZERO).ok());
                let replies: Vec<_> = replies.filter(|(source, _)| heard(source)).collect();
                lines.extend(
                    replies
                        .iter()
                        .flat_map(|(source, reply)| Self::frames(*source, reply)),
                );
            }
            match lines.is_empty() {
                true => vec!["NO DATA".into()],
                false => lines,
            }
        }
    }

    impl Port for FakeAdapter {
        fn write(&mut self, bytes: &[u8]) -> Result<()> {
            if bytes != [LINE_END] {
                self.typed.push_str(&String::from_utf8_lossy(bytes));
                return Ok(());
            }
            let command = std::mem::take(&mut self.typed);
            self.commands.lock().unwrap().push(command.clone());
            let lines = match command.as_str() {
                "" => Vec::new(),
                at if at.starts_with("AT") => vec![self.setting(at)],
                request => {
                    self.asked = true;
                    self.request(request)
                }
            };
            self.say(&lines);
            Ok(())
        }

        fn read(&mut self, _wait: Duration) -> Result<Vec<u8>> {
            match self.flaw {
                Flaw::NeverQuiet => Ok(b"log line\r".to_vec()),
                Flaw::Chatters if self.asked => Ok(b"7E8037F2231\r".to_vec()),
                _ => Ok(std::mem::take(&mut self.out)),
            }
        }
    }

    pub fn car(flaw: Flaw) -> Result<crate::transport::Car> {
        let adapter = Box::new(FakeAdapter::new(flaw));
        Ok(crate::transport::Car::new(Box::new(ElmLink::open(
            adapter,
        )?)))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{car, FakeAdapter, Flaw};
    use super::*;
    use crate::transport::{Car, ENGINE, GEARBOX};

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_frame_is_an_identifier_and_bytes() {
        assert_eq!(
            frame("612F1027E00"),
            Some((0x612, vec![0xF1, 0x02, 0x7E, 0x00]))
        );
        assert_eq!(frame("NO DATA"), None);
        assert_eq!(frame("612F"), None);
        assert_eq!(frame("612F102"), Some((0x612, vec![0xF1, 0x02])));
        assert_eq!(frame("61ZF102"), None);
        assert_eq!(frame("612F1é"), None);
    }

    #[test]
    fn the_car_reads_the_same_through_an_adapter_as_without_one() {
        let mut direct = Car::new(Box::new(crate::sim::SimLink::new()));
        let mut through = car(Flaw::None).unwrap();
        assert_eq!(through.link_name(), "ELM327");
        // a short answer, a long one over several frames, and another module
        for (target, request) in [
            (ENGINE, vec![0x3E, 0x00]),
            (ENGINE, vec![0x22, 0xF1, 0x90]),
            (ENGINE, vec![0x19, 0x02, 0x0C]),
            (GEARBOX, vec![0x22, 0xF1, 0x90]),
            (ENGINE, vec![0x09, 0x04]),
        ] {
            let plain = direct
                .request(target, &request, SECOND)
                .map(|reply| reply.data);
            let adapted = through
                .request(target, &request, SECOND)
                .map(|reply| reply.data);
            assert!(plain.is_ok(), "{request:02X?}");
            assert_eq!(adapted, plain, "{request:02X?}");
        }
        // a refusal comes through as the refusal it is, in a request of six bytes
        let stored = [0x19, 0x04, 0x25, 0x5C, 0x00, 0xFF];
        let refused = Err(Error::Negative {
            sid: 0x19,
            nrc: 0x31,
        });
        assert_eq!(
            through
                .request(ENGINE, &stored, SECOND)
                .map(|reply| reply.data),
            refused
        );
        // a module that is not there gives no answer as soon as the adapter says so,
        // and the next request works
        let asked = Instant::now();
        let nobody = through.request(0x77, &[0x3E, 0x00], 20 * SECOND);
        assert!(matches!(nobody, Err(Error::NoResponse(_))));
        assert!(asked.elapsed() < 10 * SECOND);
        assert!(through.request(ENGINE, &[0x3E, 0x00], SECOND).is_ok());
    }

    #[test]
    fn a_whole_fault_read_through_an_adapter_is_the_one_made_without() {
        let mut direct = Car::new(Box::new(crate::sim::SimLink::new()));
        let plain = crate::faults::read_all(&mut direct, |_| true).unwrap();
        let adapted = crate::faults::read_all(&mut car(Flaw::None).unwrap(), |_| true).unwrap();
        assert!(plain.len() > 2);
        assert_eq!(adapted, plain);
    }

    #[test]
    fn the_adapter_is_set_up_once_and_turned_only_when_the_module_changes() {
        let adapter = FakeAdapter::new(Flaw::None);
        let seen = adapter.commands.clone();
        let mut link = ElmLink::open(Box::new(adapter)).unwrap();
        for target in [ENGINE, ENGINE, GEARBOX] {
            link.send(target, &[0x3E, 0x00]).unwrap();
            link.recv(SECOND).unwrap();
        }
        let commands = seen.lock().unwrap().join(" ");
        // an empty line first, to end what the device was doing
        let setup = format!(" ATZ {}", SETUP.join(" "));
        let engine = "ATFCSD1230000A ATFCSM1 ATCRA612 ATCEA12 ATSTFA 3E00 3E00";
        let gearbox = "ATFCSD1830000A ATFCSM1 ATCRA618 ATCEA18 3E00";
        assert_eq!(commands, format!("{setup} {engine} {gearbox}"));
        // a request to every module hears them all and lets the engine go on;
        // another wait is told to the adapter, in its steps of four milliseconds
        link.send(FUNCTIONAL, &[0x01, 0x0C]).unwrap();
        assert_eq!(link.recv(Duration::from_millis(301)).unwrap().0, ENGINE);
        let commands = seen.lock().unwrap().join(" ");
        let all = "ATFCSD1230000A ATFCSM1 ATCF600 ATCM700 ATCEADF ATST4C 010C";
        assert!(commands.ends_with(all), "{commands}");
    }

    #[test]
    fn a_device_that_is_no_such_adapter_is_refused() {
        assert_eq!(
            car(Flaw::NotElm).err(),
            Some(link("the device is not an ELM327-compatible adapter"))
        );
        let mut clone = car(Flaw::NoAddressing).unwrap();
        assert_eq!(
            clone.request(ENGINE, &[0x3E, 0x00], SECOND).err(),
            Some(link("the adapter does not know ATCEA12"))
        );
        let mut broken = car(Flaw::BusFails).unwrap();
        assert_eq!(
            broken.request(ENGINE, &[0x3E, 0x00], SECOND).err(),
            Some(link("the adapter says: BUS ERROR"))
        );
        // a device that prints all the time ends the attempt and is not waited on
        assert_eq!(
            car(Flaw::NeverQuiet).err(),
            Some(link("the device never stops talking; it is no adapter"))
        );
        assert_eq!(
            car(Flaw::EndlessAnswer).err(),
            Some(link("the device answers ATZ without end"))
        );
    }

    #[test]
    fn a_frame_nobody_took_is_no_answer_and_the_adapter_stays_usable() {
        // with the ignition off the adapter reports an error on the bus
        let mut quiet = car(Flaw::NoAnswerOnBus).unwrap();
        for _ in 0..2 {
            let answer = quiet.request(ENGINE, &[0x3E, 0x00], SECOND);
            assert!(matches!(answer, Err(Error::NoResponse(_))), "{answer:?}");
        }
        // an answer damaged on its way is dropped whole, the part before it too
        let mut link = ElmLink::open(Box::new(FakeAdapter::new(Flaw::None))).unwrap();
        link.line("612F1100862F1900102").unwrap();
        link.line("612F1027E00").unwrap();
        link.line("612F1210304 <RX ERROR").unwrap();
        assert!(link.whole.is_empty() && link.arriving.is_none());
    }

    #[test]
    fn talk_that_never_ends_does_not_outlast_the_wait_for_an_answer() {
        let mut busy = car(Flaw::Chatters).unwrap();
        let asked = Instant::now();
        let answer = busy.request(0x77, &[0x3E, 0x00], Duration::from_millis(300));
        assert!(matches!(answer, Err(Error::NoResponse(_))), "{answer:?}");
        assert!(asked.elapsed() < 10 * SECOND);
    }

    #[test]
    fn what_was_left_on_the_line_is_dropped_before_the_adapter_is_reset() {
        let stale = FakeAdapter::new(Flaw::None).left_over("612F1027E00\r\r>MODEM\r>");
        let mut link = ElmLink::open(Box::new(stale)).unwrap();
        link.send(GEARBOX, &[0x3E, 0x00]).unwrap();
        assert_eq!(link.recv(SECOND), Ok((GEARBOX, vec![0x7E, 0x00])));
    }

    #[test]
    fn nothing_that_is_not_allowed_or_does_not_fit_reaches_the_adapter() {
        let mut link = ElmLink::open(Box::new(FakeAdapter::new(Flaw::BusFails))).unwrap();
        // a forbidden service is stopped before the bus is touched
        assert!(matches!(
            link.send(ENGINE, &[0x14, 0xFF, 0xFF, 0xFF]),
            Err(Error::Forbidden(_))
        ));
        let long = [0x22, 0xF1, 0x90, 0xF1, 0x50, 0xF1, 0x01];
        assert!(matches!(link.send(ENGINE, &long), Err(Error::Forbidden(_))));
        // the bus fails on any request, so neither of those was one
        assert!(link.send(ENGINE, &[0x3E, 0x00]).is_ok());
        assert_eq!(
            link.recv(SECOND).err(),
            Some(self::link("the adapter says: BUS ERROR"))
        );
    }

    #[test]
    fn frames_of_other_talk_and_broken_lines_are_left_out() {
        let mut link = ElmLink::open(Box::new(FakeAdapter::new(Flaw::None))).unwrap();
        for line in [
            "7E8037F2231",
            "712F1027E00",
            "612F4027E00",
            "612F1",
            "612F100",
            "612F121AABB",
            "STOPPED",
        ] {
            link.line(line).unwrap();
        }
        assert!(link.whole.is_empty());
        // a long answer ends at its length, whatever the last frame is padded with
        link.line("612F1100862F1900102").unwrap();
        link.line("618F1210304AAAAAAAA").unwrap();
        assert!(link.whole.is_empty());
        link.line("612F1210304AAAAAAAA").unwrap();
        let answer = vec![0x62, 0xF1, 0x90, 0x01, 0x02, 0x03, 0x04, 0xAA];
        assert_eq!(link.whole.pop_front(), Some((0x12, answer)));
        // an answer left over from before is not taken for the next request's
        link.line("618F1027E00").unwrap();
        link.send(ENGINE, &[0x3E, 0x00]).unwrap();
        assert_eq!(link.recv(SECOND), Ok((ENGINE, vec![0x7E, 0x00])));
        assert_eq!(
            link.line("?").err(),
            Some(self::link("the adapter says: ?"))
        );
        assert!(link.line("ERR94").is_err());
    }
}
