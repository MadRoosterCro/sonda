//! `sonda record`: record live engine data to CSV until Ctrl+C.
//!
//! Reconnects by itself if the connection drops and writes every row to disk at once.

use std::fs::File;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sonda_core::i18n::tr;
use sonda_core::record::{find_engine, probe, Recorder};
use sonda_core::{Car, Error, Result};

use crate::context::Ctx;

const RETRY_EVERY: Duration = Duration::from_secs(2);
const STATUS_EVERY: Duration = Duration::from_secs(5);

struct Run<'a> {
    ctx: &'a Ctx,
    stop: Arc<AtomicBool>,
    period: Duration,
    duration: Option<Duration>,
    recorder: Option<Recorder<File>>,
    engine: u8,
    path: PathBuf,
    links: u32,
}

/// Keeps a Mac awake while recording. The lid must stay open.
fn keep_awake() {
    if !cfg!(target_os = "macos") {
        println!(
            "{}",
            tr(
                "Turn off sleep on this computer yourself while recording.",
                "Sam isključi spavanje računala dok snimanje traje.",
            )
        );
        return;
    }
    let pid = std::process::id().to_string();
    if std::process::Command::new("caffeinate")
        .args(["-dimsu", "-w", &pid])
        .spawn()
        .is_ok()
    {
        println!(
            "{}",
            tr(
                "The Mac stays awake while recording. THE LID MUST STAY OPEN.",
                "Mac ostaje budan dok snimanje traje. POKLOPAC MORA OSTATI OTVOREN.",
            )
        );
    }
}

impl Run<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
            || self
                .duration
                .is_some_and(|d| self.recorder.as_ref().is_some_and(|r| r.elapsed() >= d))
    }

    /// Sleeps in short steps so Ctrl+C is noticed quickly.
    fn sleep(&self, total: Duration) {
        let end = Instant::now() + total;
        while Instant::now() < end && !self.stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(20).min(end - Instant::now()));
        }
    }

    /// Probes the car and opens the file on the first successful connection.
    fn prepare(&mut self, car: &mut Car) -> Result<()> {
        if self.recorder.is_some() {
            return Ok(());
        }
        let engine = find_engine(car)?.ok_or_else(|| {
            Error::Link(
                tr(
                    "the engine module does not answer (is the engine running?)",
                    "računalo motora ne odgovara (radi li motor?)",
                )
                .into(),
            )
        })?;
        let signals = probe(car, engine)?;
        if signals.is_empty() {
            return Err(Error::Link("the engine module gives no OBD values".into()));
        }
        let io = |e: std::io::Error| Error::Io(format!("{}: {e}", self.path.display()));
        std::fs::create_dir_all(&self.ctx.out).map_err(io)?;
        let recorder = Recorder::new(File::create(&self.path).map_err(io)?, signals)?;
        println!(
            "{} {} {}: {}",
            tr("Recording", "Snimam"),
            recorder.column_names().len(),
            tr("values", "vrijednosti"),
            recorder.column_names().join(", ")
        );
        println!(
            "{}: {}",
            tr("Recording to", "Snimam u"),
            self.path.display()
        );
        self.engine = engine;
        self.recorder = Some(recorder);
        Ok(())
    }

    fn print_status(&self, rows_before: u64, since: Instant) {
        let Some(rec) = &self.recorder else { return };
        let rate = (rec.rows() - rows_before) as f64 / since.elapsed().as_secs_f64();
        let show = |v: Option<f64>| v.map(|x| format!("{x:.0}")).unwrap_or_else(|| "?".into());
        println!(
            "{} {:>6}  {rate:4.1}/s  rpm {}  km/h {}  {} {} C",
            tr("rows", "redova"),
            rec.rows(),
            show(rec.latest.rpm),
            show(rec.latest.speed_kmh),
            tr("coolant", "rashladna"),
            show(rec.latest.coolant_c)
        );
    }

    /// Records until stopped or until the connection breaks.
    fn record_while_connected(&mut self, car: &mut Car) -> Result<()> {
        let (mut last_status, mut rows_at_status) = (Instant::now(), 0);
        while !self.stopped() {
            let cycle_start = Instant::now();
            let (engine, links) = (self.engine, self.links);
            let Some(rec) = self.recorder.as_mut() else {
                return Ok(());
            };
            rec.step(car, engine, links)?;
            if last_status.elapsed() >= STATUS_EVERY {
                self.print_status(rows_at_status, last_status);
                last_status = Instant::now();
                rows_at_status = self.recorder.as_ref().map_or(0, Recorder::rows);
            }
            self.sleep(self.period.saturating_sub(cycle_start.elapsed()));
        }
        Ok(())
    }

    fn attempt(&mut self) -> Result<()> {
        let mut session = self.ctx.connect(Duration::from_secs(3))?;
        self.prepare(&mut session.car)?;
        self.links += 1;
        println!(
            "{} ({}) - {}",
            tr("CONNECTED", "SPOJENO"),
            session.car.link_name(),
            tr(
                "recording. Stop with Ctrl+C",
                "snimanje radi. Zaustavljanje: Ctrl+C"
            )
        );
        self.record_while_connected(&mut session.car)
    }
}

pub fn run(ctx: &Ctx, hz: f64, duration: Option<f64>) -> Result<ExitCode> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))
        .map_err(|e| Error::Io(format!("cannot install the Ctrl+C handler: {e}")))?;
    keep_awake();
    let mut run = Run {
        ctx,
        stop,
        period: Duration::from_secs_f64(1.0 / hz.clamp(0.1, 50.0)),
        duration: duration.map(Duration::from_secs_f64),
        recorder: None,
        engine: 0,
        path: ctx.file_path("drive", "csv"),
        links: 0,
    };
    let mut waiting = false;
    while !run.stopped() {
        match run.attempt() {
            Ok(()) => waiting = false,
            Err(e @ Error::Io(_)) => return Err(e),
            Err(e) if !waiting => {
                println!(
                    "{}: {e}\n  {}",
                    tr("NO CONNECTION", "NEMA VEZE"),
                    tr(
                        "Retrying every 2 seconds, nothing needs to be touched...",
                        "Pokušavam ponovno svake 2 sekunde, ne treba ništa dirati...",
                    )
                );
                waiting = true;
            }
            Err(_) => {}
        }
        if !run.stopped() {
            run.sleep(RETRY_EVERY);
        }
    }
    let Some(rec) = run.recorder else {
        println!(
            "\n{}",
            tr(
                "Stopped before anything was recorded.",
                "Zaustavljeno prije nego što je išta snimljeno."
            )
        );
        return Ok(ExitCode::FAILURE);
    };
    println!(
        "\n{}: {}, {}: {}",
        tr("Recording stopped. Rows", "Snimanje zaustavljeno. Redova"),
        rec.rows(),
        tr("connections", "spajanja"),
        run.links
    );
    println!("{}: {}", tr("File", "Datoteka"), run.path.display());
    Ok(ExitCode::SUCCESS)
}
