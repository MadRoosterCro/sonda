//! The recording loop: connect, record, reconnect by itself, until stopped.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::record::{find_engine_while, note_adapter, note_vin, probe, Latest, Recorder};
use crate::session::{Options, Session};
use crate::transport::Car;
use crate::uds::read_vin;

const RETRY_EVERY: Duration = Duration::from_secs(2);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

pub struct Plan {
    /// Where the rows are written. `None` reads without keeping a file.
    pub path: Option<PathBuf>,
    /// Shortest time between two rows.
    pub period: Duration,
    /// Stop by itself after this long. `None` records until `stop` is set.
    pub duration: Option<Duration>,
    /// How often a `Status` event is sent.
    pub status_every: Duration,
    /// Read only the key values on every row. See [`Recorder::dense`].
    pub dense: bool,
    /// Send every row as a `Row` event, for a live view.
    pub rows: bool,
}

impl Plan {
    /// A plan that keeps no file and sends every row: for watching values live.
    pub fn watch(hz: f64) -> Plan {
        Plan {
            path: None,
            rows: true,
            ..Plan::new(PathBuf::new(), hz, None)
        }
    }

    /// `hz` is clamped to 0.1 to 50 rows per second.
    pub fn new(path: PathBuf, hz: f64, duration_s: Option<f64>) -> Plan {
        let period = Duration::from_secs_f64(1.0 / hz.clamp(0.1, 50.0));
        let duration = duration_s.map(Duration::from_secs_f64);
        Plan {
            path: Some(path),
            period,
            duration,
            status_every: Duration::from_secs(5),
            dense: false,
            rows: false,
        }
    }
}

/// What happens while recording, for the front end to show.
pub enum Event<'a> {
    /// The values are known and the file, if one is kept, is open. Sent once.
    Recording {
        columns: &'a [&'static str],
        path: Option<&'a Path>,
    },
    /// One row: seconds since the start and the values in the order of the columns.
    /// Sent only when the plan asks for rows.
    Row { t_s: f64, values: &'a [Option<f64>] },
    /// Sent on every connection, so also after a reconnect.
    Connected { link: &'static str },
    Status {
        rows: u64,
        rate: f64,
        latest: &'a Latest,
    },
    /// Sent once per outage. The loop keeps retrying.
    NoConnection(&'a Error),
}

pub struct Summary {
    pub rows: u64,
    pub connections: u32,
    /// The file, when one was kept.
    pub path: Option<PathBuf>,
}

struct Run<'a> {
    options: &'a Options,
    plan: &'a Plan,
    stop: &'a AtomicBool,
    on_event: &'a mut dyn FnMut(Event),
    recorder: Option<Recorder<Box<dyn Write>>>,
    engine: u8,
    connections: u32,
}

impl Run<'_> {
    fn stopped(&self) -> bool {
        let timed_out = |d| self.recorder.as_ref().is_some_and(|r| r.elapsed() >= d);
        self.stop.load(Ordering::Relaxed) || self.plan.duration.is_some_and(timed_out)
    }

    /// Sleeps in short steps so a stop is noticed quickly.
    fn sleep(&self, total: Duration) {
        let end = Instant::now() + total;
        while Instant::now() < end && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20).min(end - Instant::now()));
        }
    }

    /// The file the rows go to, or nothing that keeps them when the plan has no file.
    fn open(&self) -> Result<Box<dyn Write>> {
        let Some(path) = &self.plan.path else {
            return Ok(Box::new(std::io::sink()));
        };
        let io = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        Ok(Box::new(File::create(path).map_err(io)?))
    }

    /// Probes the car and opens the file on the first successful connection.
    fn prepare(&mut self, session: &mut Session) -> Result<()> {
        if self.recorder.is_some() {
            return Ok(());
        }
        let car = &mut session.car;
        let no_engine = tr(
            "the engine module does not answer (is the engine running?)",
            "računalo motora ne odgovara (radi li motor?)",
        );
        let stop = self.stop;
        let found = find_engine_while(car, &|| !stop.load(Ordering::Relaxed))?;
        if stop.load(Ordering::Relaxed) {
            // stopped during the search: no probe, no file, no events
            return Err(Error::Link("stopped".into()));
        }
        let engine = found.ok_or_else(|| Error::Link(no_engine.into()))?;
        let signals = probe(car, engine)?;
        if signals.is_empty() {
            return Err(Error::Link("the engine module gives no OBD values".into()));
        }
        let mut out = self.open()?;
        // a file that is kept says which car it is of; a VIN that cannot be read is
        // no reason to lose the recording
        if self.plan.path.is_some() {
            // the gateway's, or the one of the engine module that was just found
            let vin = match session.vin.clone() {
                Some(vin) => Some(vin),
                None => read_vin(&mut session.car, engine).ok().flatten(),
            };
            if let Some(vin) = self.options.vin(vin.as_deref()) {
                note_vin(&mut out, &vin)?;
            }
            if session.car.link_name() == crate::elm::LINK_NAME {
                note_adapter(&mut out)?;
            }
        }
        let recorder = Recorder::new(out, signals)?.dense(self.plan.dense);
        (self.on_event)(Event::Recording {
            columns: recorder.column_names(),
            path: self.plan.path.as_deref(),
        });
        self.engine = engine;
        self.recorder = Some(recorder);
        Ok(())
    }

    fn report(&mut self, rows_before: u64, since: Instant) {
        let Some(rec) = &self.recorder else { return };
        let rate = (rec.rows() - rows_before) as f64 / since.elapsed().as_secs_f64();
        (self.on_event)(Event::Status {
            rows: rec.rows(),
            rate,
            latest: &rec.latest,
        });
    }

    /// Records until stopped or until the connection breaks.
    fn record_while_connected(&mut self, car: &mut Car) -> Result<()> {
        let (mut last_status, mut rows_at_status) = (Instant::now(), 0);
        while !self.stopped() {
            let cycle_start = Instant::now();
            let (engine, connections) = (self.engine, self.connections);
            let Some(rec) = self.recorder.as_mut() else {
                return Ok(());
            };
            if rec.step(car, engine, connections)? && self.plan.rows {
                let (t_s, values) = rec.last_row();
                (self.on_event)(Event::Row { t_s, values });
            }
            if last_status.elapsed() >= self.plan.status_every {
                self.report(rows_at_status, last_status);
                last_status = Instant::now();
                rows_at_status = self.recorder.as_ref().map_or(0, Recorder::rows);
            }
            self.sleep(self.plan.period.saturating_sub(cycle_start.elapsed()));
        }
        Ok(())
    }

    fn attempt(&mut self) -> Result<()> {
        let mut session = self.options.connect(CONNECT_TIMEOUT)?;
        self.prepare(&mut session)?;
        self.connections += 1;
        (self.on_event)(Event::Connected {
            link: session.car.link_name(),
        });
        self.record_while_connected(&mut session.car)
    }
}

/// Records until `stop` is set or the plan's duration passes.
///
/// A broken connection is retried every 2 seconds. Only a file error ends the loop
/// early. Returns `None` if nothing was recorded.
pub fn run(
    options: &Options,
    plan: &Plan,
    stop: &AtomicBool,
    on_event: &mut dyn FnMut(Event),
) -> Result<Option<Summary>> {
    let (recorder, engine, connections) = (None, 0, 0);
    let mut run = Run {
        options,
        plan,
        stop,
        on_event,
        recorder,
        engine,
        connections,
    };
    let mut waiting = false;
    while !run.stopped() {
        match run.attempt() {
            Ok(()) => waiting = false,
            Err(e @ Error::Io(_)) => return Err(e),
            // a search cut short by the stop is not a lost connection
            Err(_) if run.stopped() => {}
            Err(e) if !waiting => {
                (run.on_event)(Event::NoConnection(&e));
                waiting = true;
            }
            Err(_) => {}
        }
        if !run.stopped() {
            run.sleep(RETRY_EVERY);
        }
    }
    let connections = run.connections;
    let path = plan.path.clone();
    Ok(run.recorder.map(|rec| Summary {
        rows: rec.rows(),
        connections,
        path,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::ProtocolChoice;

    fn sim() -> Options {
        Options {
            sim: true,
            ip: None,
            protocol: ProtocolChoice::Auto,
            hide_vin: false,
            adapter: None,
        }
    }

    fn temp_csv(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sonda-test-{}-{name}", std::process::id()));
        dir.join("drive.csv")
    }

    #[test]
    fn records_the_simulated_car_until_the_duration_passes() {
        let plan = Plan::new(temp_csv("duration"), 50.0, Some(0.3));
        let mut seen = Vec::new();
        let mut on_event = |e: Event| {
            seen.push(match e {
                Event::Recording { .. } => "recording",
                Event::Connected { .. } => "connected",
                Event::Status { .. } => "status",
                Event::Row { .. } => "row",
                Event::NoConnection(_) => "no connection",
            })
        };
        let stop = AtomicBool::new(false);
        let summary = run(&sim(), &plan, &stop, &mut on_event).unwrap().unwrap();
        assert_eq!(seen, ["recording", "connected"]);
        assert!(summary.rows >= 3, "rows: {}", summary.rows);
        assert_eq!(summary.connections, 1);
        let path = plan.path.as_ref().unwrap();
        assert_eq!(summary.path.as_ref(), Some(path));
        let text = std::fs::read_to_string(path).unwrap();
        // the VIN, the header, then the rows
        assert!(
            text.starts_with("# vin=SIMULATEDCAR00001\ntime,t_s,"),
            "{text}"
        );
        assert_eq!(text.lines().count() as u64, summary.rows + 2);
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    #[test]
    fn watching_sends_every_row_and_keeps_no_file() {
        let mut plan = Plan::watch(50.0);
        plan.duration = Some(Duration::from_secs_f64(0.3));
        let (mut rows, mut width, mut file) = (0, 0, true);
        let mut times = Vec::new();
        let mut on_event = |e: Event| match e {
            Event::Recording { columns, path } => {
                width = columns.len();
                file = path.is_some();
            }
            Event::Row { t_s, values } => {
                rows += 1;
                times.push(t_s);
                assert_eq!(values.len(), width);
                assert!(values.iter().any(Option::is_some));
            }
            _ => {}
        };
        let stop = AtomicBool::new(false);
        let summary = run(&sim(), &plan, &stop, &mut on_event).unwrap().unwrap();
        assert!(!file);
        assert!(summary.path.is_none());
        assert_eq!(rows, summary.rows);
        assert!(rows >= 3, "rows: {rows}");
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn a_stop_before_the_start_records_nothing_and_creates_no_file() {
        let plan = Plan::new(temp_csv("stopped"), 5.0, None);
        let stop = AtomicBool::new(true);
        assert!(run(&sim(), &plan, &stop, &mut |_| {}).unwrap().is_none());
        assert!(!plan.path.unwrap().exists());
    }
}
