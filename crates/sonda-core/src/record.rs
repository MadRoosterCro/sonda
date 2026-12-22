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
use crate::uds::{hex, read_pid, scan_modules_while, PidMethod};

/// Slow values (temperatures...) are read every this many cycles.
const SLOW_EVERY: u64 = 10;
const PID_TIMEOUT: Duration = Duration::from_millis(400);
const PROBE_TIMEOUT: Duration = Duration::from_millis(800);
const FAILED_CYCLES_BEFORE_GIVING_UP: u32 = 5;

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
    pub latest: Latest,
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
            rows: 0,
            failed: 0,
            latest: Latest::default(),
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
    /// `link` is the number of the current connection, so reconnects show in the file.
    /// Returns [`Error::Link`] after several cycles in a row without any answer.
    pub fn step(&mut self, car: &mut Car, engine: u8, link: u32) -> Result<bool> {
        let t = self.start.elapsed().as_secs_f64();
        let mut values: Vec<Option<f64>> = vec![None; self.columns.len()];
        let mut raw: Vec<String> = vec![String::new(); self.signals.len()];
        let mut answered = false;
        for i in 0..self.signals.len() {
            let (pid, method) = (self.signals[i].pid, self.signals[i].method);
            if pid.slow && !self.cycle.is_multiple_of(SLOW_EVERY) {
                continue;
            }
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
}
