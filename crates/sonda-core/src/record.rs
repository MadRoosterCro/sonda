//! Recording live engine data to CSV while driving.
//!
//! [`probe`] finds out which PIDs the engine module really answers. [`Recorder`] then
//! writes one CSV row per call to [`Recorder::step`], flushing each row to disk.

use std::io::Write;
use std::time::{Duration, Instant};

use crate::clock;
use crate::error::{Error, Result};
use crate::pids::{round2, Pid, PIDS};
use crate::transport::{Car, ENGINE, FUNCTIONAL};
use crate::uds::{hex, read_pid, scan_modules_while, PidMethod, VIN_HIDDEN};

/// Slow values (temperatures...) are read every this many cycles.
const SLOW_EVERY: u64 = 10;
const PID_TIMEOUT: Duration = Duration::from_millis(400);
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);
const FAILED_CYCLES_BEFORE_GIVING_UP: u32 = 5;

/// A line before the header that says something about the whole recording starts
/// with this. Readers of the table skip such lines, so a recording from before the
/// notes still opens. A Sonda from before the notes does not open one that has them.
const NOTE_MARK: char = '#';
/// The note that holds the car's VIN, as it was to be shown when recording began.
const VIN_NOTE: &str = "# vin=";
/// The note that holds what a recording was made through, one of `VIAS`.
const VIA_NOTE: &str = "# via=";
const VIAS: [&str; 2] = ["cable", "adapter"];
/// A VIN has 17 characters; a longer note is not one Sonda wrote.
const VIN_LENGTH: usize = 17;

// Whether the text reads as a VIN, whole or with its end hidden. What a module
// answers is not trusted to be one, and neither is what a file holds.
fn is_vin(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == VIN_HIDDEN;
    text.chars().count() == VIN_LENGTH && text.chars().all(plain)
}

/// Writes the VIN as the first line of a recording. `vin` is what may be saved:
/// already hidden when the user asked for that. Text that does not read as a VIN is
/// left out, so it cannot break the table that follows.
pub fn note_vin(out: &mut impl Write, vin: &str) -> Result<()> {
    if !is_vin(vin) {
        return Ok(());
    }
    writeln!(out, "{VIN_NOTE}{vin}").map_err(io)
}

// What a recording made over the link named `link` was made through. The
// simulated car is reached through nothing.
fn via_of(link: &str) -> Option<&'static str> {
    match link {
        crate::elm::LINK_NAME => Some(VIAS[1]),
        crate::hsfz::LINK_NAME | crate::doip::LINK_NAME => Some(VIAS[0]),
        _ => None,
    }
}

/// Notes what a recording was made through, the cable or an OBD adapter, which
/// reads more slowly. `link` is the name of the connection.
pub fn note_via(out: &mut impl Write, link: &str) -> Result<()> {
    match via_of(link) {
        Some(via) => writeln!(out, "{VIA_NOTE}{via}").map_err(io),
        None => Ok(()),
    }
}

/// What a recording says it was made through: `cable`, `adapter`, or nothing for
/// one from before the note and for one of the simulated car.
pub fn noted_via(text: &str) -> Option<&'static str> {
    let notes = &text[..text.len() - table_of(text).len()];
    let said = notes.lines().find_map(|line| line.strip_prefix(VIA_NOTE))?;
    VIAS.into_iter().find(|via| *via == said)
}

/// The table of a recording, without the notes before its header.
pub fn table_of(text: &str) -> &str {
    let mut rest = text;
    while rest.starts_with(NOTE_MARK) {
        rest = rest.split_once('\n').map_or("", |(_, after)| after);
    }
    rest
}

/// The VIN noted in a recording, if it has one that reads as a VIN.
pub fn noted_vin(text: &str) -> Option<&str> {
    let notes = &text[..text.len() - table_of(text).len()];
    let vin = notes.lines().find_map(|line| line.strip_prefix(VIN_NOTE))?;
    is_vin(vin).then_some(vin)
}

/// One PID the engine module answers, and how to read it.
pub struct Signal {
    pub pid: &'static Pid,
    pub method: PidMethod,
    pub columns: Vec<&'static str>,
    /// Raw bytes seen while probing.
    pub sample: Vec<u8>,
}

fn soft<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(v) => Ok(Some(v)),
        Err(Error::NoResponse(_)) | Err(Error::Negative { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The method by which a module gives engine speed (PID 0x0C), if it does.
fn answers_as_engine(car: &mut Car, address: u8) -> Result<bool> {
    for method in [PidMethod::Obd, PidMethod::Uds] {
        let data = soft(read_pid(
            car,
            address,
            0x0C,
            method,
            Duration::from_millis(600),
        ))?;
        if data.is_some_and(|d| d.len() >= 2) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Finds the engine control module. Does not assume 0x12: it checks.
pub fn find_engine(car: &mut Car) -> Result<Option<u8>> {
    find_engine_while(car, &|| true)
}

/// Like `find_engine`, but gives up the slow search once `keep_going` returns `false`.
pub fn find_engine_while(car: &mut Car, keep_going: &dyn Fn() -> bool) -> Result<Option<u8>> {
    if answers_as_engine(car, ENGINE)? {
        return Ok(Some(ENGINE));
    }
    if let Some(reply) = soft(car.request(FUNCTIONAL, &[0x01, 0x0C], Duration::from_secs(1)))? {
        return Ok(Some(reply.source));
    }
    for address in scan_modules_while(car, |_, _| keep_going())? {
        if !keep_going() {
            return Ok(None);
        }
        if address != ENGINE && answers_as_engine(car, address)? {
            return Ok(Some(address));
        }
    }
    if !keep_going() {
        return Ok(None);
    }
    // last option: 0x12 exists but gives no OBD PIDs
    Ok(crate::uds::engine_answers(car)?.then_some(ENGINE))
}

fn probe_one(car: &mut Car, engine: u8, pid: &'static Pid) -> Result<Option<Signal>> {
    for method in PidMethod::ALL {
        let Some(sample) = soft(read_pid(car, engine, pid.pid, method, PROBE_TIMEOUT))? else {
            continue;
        };
        let columns = pid.decode(&sample).into_iter().map(|(c, _)| c).collect();
        return Ok(Some(Signal {
            pid,
            method,
            columns,
            sample,
        }));
    }
    Ok(None)
}

/// Tries every known PID with every method. Nothing is assumed.
pub fn probe(car: &mut Car, engine: u8) -> Result<Vec<Signal>> {
    let mut signals = Vec::new();
    for pid in PIDS {
        if let Some(signal) = probe_one(car, engine, pid)? {
            signals.push(signal);
        }
    }
    Ok(signals)
}

/// Known PIDs that are not among `signals`.
pub fn missing(signals: &[Signal]) -> Vec<&'static Pid> {
    let absent = |p: &&Pid| signals.iter().all(|s| s.pid.pid != p.pid);
    PIDS.iter().filter(absent).collect()
}

/// What one recorded row contained, for progress display.
#[derive(Debug, Default, Clone)]
pub struct Latest {
    pub rpm: Option<f64>,
    pub speed_kmh: Option<f64>,
    pub coolant_c: Option<f64>,
}

pub struct Recorder<W: Write> {
    out: W,
    signals: Vec<Signal>,
    columns: Vec<&'static str>,
    start: Instant,
    cycle: u64,
    rows: u64,
    failed: u32,
    dense: bool,
    pub latest: Latest,
    /// The seconds and the values of the row written last, in the order of the columns.
    last: (f64, Vec<Option<f64>>),
}

fn io(e: std::io::Error) -> Error {
    Error::Io(format!("writing the recording failed: {e}"))
}

impl<W: Write> Recorder<W> {
    /// Writes the CSV header: time, t_s, link, decoded columns, then raw bytes per PID.
    pub fn new(mut out: W, signals: Vec<Signal>) -> Result<Self> {
        let mut columns: Vec<&'static str> = Vec::new();
        for column in signals.iter().flat_map(|s| s.columns.iter()) {
            if !columns.contains(column) {
                columns.push(column);
            }
        }
        let raw: Vec<String> = signals
            .iter()
            .map(|s| format!("raw_{:02X}", s.pid.pid))
            .collect();
        writeln!(out, "time,t_s,link,{},{}", columns.join(","), raw.join(",")).map_err(io)?;
        out.flush().map_err(io)?;
        let start = Instant::now();
        Ok(Recorder {
            out,
            signals,
            columns,
            start,
            cycle: 0,
            dense: false,
            rows: 0,
            failed: 0,
            latest: Latest::default(),
            last: (0.0, Vec::new()),
        })
    }

    pub fn rows(&self) -> u64 {
        self.rows
    }

    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    pub fn column_names(&self) -> &[&'static str] {
        &self.columns
    }

    /// The row written last: its seconds since the start and its values in the order
    /// of the columns. A value that was not read for that row is `None`.
    pub fn last_row(&self) -> (f64, &[Option<f64>]) {
        (self.last.0, &self.last.1)
    }

    fn remember(&mut self, column: &str, value: f64) {
        match column {
            "rpm" => self.latest.rpm = Some(value),
            "speed_kmh" => self.latest.speed_kmh = Some(value),
            "coolant_c" => self.latest.coolant_c = Some(value),
            _ => {}
        }
    }

    /// Reads all due PIDs once and writes a row if at least one answered.
    ///
    /// With `on`, only the values a pull is judged by are read on every row and each
    /// of the others on every tenth, so rows come closer together. The others take
    /// turns, which keeps the rows evenly apart. The file has the same columns.
    pub fn dense(mut self, on: bool) -> Self {
        self.dense = on;
        self
    }

    // Whether the value at `i` is read in this cycle.
    fn due(&self, i: usize) -> bool {
        let pid = self.signals[i].pid;
        if pid.slow {
            return self.cycle.is_multiple_of(SLOW_EVERY);
        }
        let every_row = !self.dense || pid.key();
        every_row || (self.cycle + i as u64).is_multiple_of(SLOW_EVERY)
    }

    /// `link` is the number of the current connection, so reconnects show in the file.
    /// Returns [`Error::Link`] after several cycles in a row without any answer.
    pub fn step(&mut self, car: &mut Car, engine: u8, link: u32) -> Result<bool> {
        let t = self.start.elapsed().as_secs_f64();
        let mut values: Vec<Option<f64>> = vec![None; self.columns.len()];
        let mut raw: Vec<String> = vec![String::new(); self.signals.len()];
        let (mut asked, mut answered) = (false, false);
        for i in 0..self.signals.len() {
            let (pid, method) = (self.signals[i].pid, self.signals[i].method);
            if !self.due(i) {
                continue;
            }
            asked = true;
            let Some(data) = soft(read_pid(car, engine, pid.pid, method, PID_TIMEOUT))? else {
                continue;
            };
            answered = true;
            raw[i] = hex(&data);
            for (column, value) in pid.decode(&data) {
                self.remember(column, value);
                if let Some(at) = self.columns.iter().position(|c| *c == column) {
                    values[at] = Some(round2(value));
                }
            }
        }
        self.cycle += 1;
        // a cycle in which nothing was due says nothing about the connection
        if !asked {
            return Ok(false);
        }
        if !answered {
            self.failed += 1;
            if self.failed >= FAILED_CYCLES_BEFORE_GIVING_UP {
                self.failed = 0;
                return Err(Error::Link("the engine module stopped answering".into()));
            }
            return Ok(false);
        }
        self.failed = 0;
        self.write_row(t, link, &values, &raw)?;
        self.last = (t, values);
        Ok(true)
    }

    fn write_row(
        &mut self,
        t: f64,
        link: u32,
        values: &[Option<f64>],
        raw: &[String],
    ) -> Result<()> {
        let cells: Vec<String> = values
            .iter()
            .map(|v| v.map(|x| x.to_string()).unwrap_or_default())
            .collect();
        writeln!(
            self.out,
            "{},{t:.3},{link},{},{}",
            clock::iso_millis(),
            cells.join(","),
            raw.join(",")
        )
        .map_err(io)?;
        self.out.flush().map_err(io)?;
        self.rows += 1;
        Ok(())
    }

    pub fn into_inner(self) -> W {
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::SimLink;

    #[test]
    fn what_a_recording_was_made_through_is_noted_and_read_back() {
        // the adapter's note is one more line before the header
        let mut slow = Vec::new();
        note_vin(&mut slow, "TESTCAR0000000001").unwrap();
        note_via(&mut slow, crate::elm::LINK_NAME).unwrap();
        slow.extend_from_slice(b"time,t_s\n");
        let slow = String::from_utf8(slow).unwrap();
        assert_eq!(slow.lines().nth(1), Some("# via=adapter"));
        assert_eq!(table_of(&slow), "time,t_s\n");
        assert_eq!(noted_vin(&slow), Some("TESTCAR0000000001"));
        assert_eq!(noted_via(&slow), Some("adapter"));
        // both cables are the cable, and the simulated car leaves no note
        let noted = |link: &str| {
            let mut out = Vec::new();
            note_via(&mut out, link).unwrap();
            String::from_utf8(out).unwrap() + "time,t_s\n"
        };
        assert_eq!(noted_via(&noted(crate::hsfz::LINK_NAME)), Some("cable"));
        assert_eq!(noted_via(&noted(crate::doip::LINK_NAME)), Some("cable"));
        assert_eq!(noted(crate::sim::LINK_NAME), "time,t_s\n");
        // a recording from before the note, and a note Sonda did not write
        assert_eq!(noted_via("# vin=TESTCAR0000000001\ntime,t_s\n"), None);
        assert_eq!(noted_via("# via=wifi\ntime,t_s\n"), None);
    }

    #[test]
    fn a_vin_is_noted_before_the_header_and_read_back() {
        let mut out = Vec::new();
        note_vin(&mut out, "TESTCAR0000000001").unwrap();
        out.extend_from_slice(b"time,t_s\nx,0\n");
        let text = String::from_utf8(out).unwrap();
        assert_eq!(table_of(&text), "time,t_s\nx,0\n");
        assert_eq!(noted_vin(&text), Some("TESTCAR0000000001"));
        let hidden =
            "# vin=TESTCAR000\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\ntime,t_s\n";
        assert!(noted_vin(hidden).unwrap().starts_with("TESTCAR000"));
        // a recording from before the note, and a note that is not a VIN
        assert_eq!(table_of("time,t_s\n"), "time,t_s\n");
        assert_eq!(noted_vin("time,t_s\n# vin=TESTCAR0000000001\n"), None);
        assert_eq!(noted_vin("# vin=SHORT\ntime,t_s\n"), None);
        assert_eq!(noted_vin("# vin=TESTCAR00000<b>01\ntime,t_s\n"), None);
        assert_eq!(table_of("# vin=half"), "");
        // what a module answers is written only when it reads as a VIN
        let mut odd = Vec::new();
        note_vin(&mut odd, "TESTCAR\n000000001").unwrap();
        assert!(odd.is_empty());
    }

    #[test]
    fn records_rows_from_the_simulated_car() {
        let mut car = Car::new(Box::new(SimLink::new()));
        let engine = find_engine(&mut car).unwrap().unwrap();
        assert_eq!(engine, ENGINE);
        let signals = probe(&mut car, engine).unwrap();
        assert!(signals.iter().any(|s| s.pid.pid == 0x0C));
        assert!(
            signals.iter().all(|s| s.pid.pid != 0x62),
            "the simulated car has no torque PID"
        );

        let mut rec = Recorder::new(Vec::new(), signals).unwrap();
        assert!(rec.step(&mut car, engine, 1).unwrap());
        assert!(rec.step(&mut car, engine, 1).unwrap());
        assert_eq!(rec.rows(), 2);
        assert!(rec.latest.rpm.unwrap() >= 700.0);

        let text = String::from_utf8(rec.into_inner()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("time,t_s,link,"));
        let width = lines[0].split(',').count();
        assert!(lines[1..].iter().all(|l| l.split(',').count() == width));
    }

    #[test]
    fn slow_values_are_skipped_between_slow_cycles() {
        let mut car = Car::new(Box::new(SimLink::new()));
        let signals = probe(&mut car, ENGINE).unwrap();
        let mut rec = Recorder::new(Vec::new(), signals).unwrap();
        rec.step(&mut car, ENGINE, 1).unwrap();
        rec.step(&mut car, ENGINE, 1).unwrap();
        let at = rec
            .column_names()
            .iter()
            .position(|c| *c == "coolant_c")
            .unwrap()
            + 3;
        let text = String::from_utf8(rec.into_inner()).unwrap();
        let cell = |line: usize| {
            text.lines()
                .nth(line)
                .unwrap()
                .split(',')
                .nth(at)
                .unwrap()
                .to_string()
        };
        assert!(!cell(1).is_empty(), "first cycle reads slow values");
        assert!(cell(2).is_empty(), "second cycle skips slow values");
    }

    // How many of `cycles` rows hold a value in each column, for a dense or plain run.
    fn filled(dense: bool, cycles: usize) -> Vec<(&'static str, usize)> {
        let mut car = Car::new(Box::new(SimLink::new()));
        let signals = probe(&mut car, ENGINE).unwrap();
        let mut rec = Recorder::new(Vec::new(), signals).unwrap().dense(dense);
        for _ in 0..cycles {
            rec.step(&mut car, ENGINE, 1).unwrap();
        }
        let names: Vec<&'static str> = rec.column_names().to_vec();
        let text = String::from_utf8(rec.into_inner()).unwrap();
        let count = |at: usize| {
            let cell = |line: &str| !line.split(',').nth(at + 3).unwrap().is_empty();
            text.lines().skip(1).filter(|line| cell(line)).count()
        };
        names
            .iter()
            .enumerate()
            .map(|(at, name)| (*name, count(at)))
            .collect()
    }

    #[test]
    fn a_dense_recording_reads_key_values_every_row_and_the_rest_every_tenth() {
        let of = |rows: &[(&str, usize)], name: &str| rows.iter().find(|r| r.0 == name).unwrap().1;
        let (dense, plain) = (filled(true, 20), filled(false, 20));
        for key in [
            "rpm",
            "speed_kmh",
            "pedal_d_pct",
            "boost_a_actual_kpa",
            "maf_gs",
        ] {
            assert_eq!(of(&dense, key), 20, "{key}");
        }
        // every other value still comes, twice in twenty rows, and slow ones as before
        for (name, count) in &dense {
            assert!([2, 20].contains(count), "{name}: {count}");
        }
        assert_eq!(of(&dense, "load_pct"), 2);
        assert_eq!(of(&plain, "load_pct"), 20);
        assert_eq!(of(&dense, "coolant_c"), of(&plain, "coolant_c"));
        assert_eq!(dense.len(), plain.len());
    }

    #[test]
    fn a_dense_recording_without_key_values_does_not_take_idle_cycles_for_an_outage() {
        let mut car = Car::new(Box::new(SimLink::new()));
        let mut signals = probe(&mut car, ENGINE).unwrap();
        signals.retain(|s| !s.pid.key());
        assert!(!signals.is_empty());
        let mut rec = Recorder::new(Vec::new(), signals).unwrap().dense(true);
        let mut rows = 0;
        for _ in 0..30 {
            rows += usize::from(rec.step(&mut car, ENGINE, 1).unwrap());
        }
        assert!((3..30).contains(&rows), "{rows} rows");
    }

    #[test]
    fn torque_asked_and_given_are_read_in_the_same_rows() {
        let key = |pid: u8| PIDS.iter().find(|p| p.pid == pid).unwrap().key();
        assert!(key(0x61) && key(0x62));
        assert!(!key(0x69) && !key(0x71) && !key(0x05));
    }

    #[test]
    fn the_rest_of_a_dense_recording_takes_turns() {
        // every value Sonda knows, as a car that answers them all would give
        let signal = |pid: &'static Pid| Signal {
            pid,
            method: PidMethod::Obd,
            columns: Vec::new(),
            sample: Vec::new(),
        };
        let all: Vec<Signal> = PIDS.iter().map(signal).collect();
        let mut rec = Recorder::new(Vec::new(), all).unwrap().dense(true);
        let other = |s: &Signal| !s.pid.key() && !s.pid.slow;
        let others = rec.signals.iter().filter(|s| other(s)).count();
        let mut times = vec![0; rec.signals.len()];
        for cycle in 0..SLOW_EVERY {
            rec.cycle = cycle;
            let due: Vec<usize> = (0..rec.signals.len()).filter(|i| rec.due(*i)).collect();
            let extra = due.iter().filter(|i| other(&rec.signals[**i])).count();
            // spread over the cycles, not all in one
            assert!(
                extra <= others.div_ceil(10) + 1,
                "{extra} of {others} in cycle {cycle}"
            );
            due.iter().for_each(|i| times[*i] += 1);
        }
        for (i, signal) in rec.signals.iter().enumerate() {
            let expected = if signal.pid.key() && !signal.pid.slow {
                10
            } else {
                1
            };
            assert_eq!(times[i], expected, "PID {:02X}", signal.pid.pid);
        }
    }
}
