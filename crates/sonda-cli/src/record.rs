//! `sonda record`: record live engine data to CSV until Ctrl+C.

use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use sonda_core::drive::{self, Event, Plan};
use sonda_core::i18n::tr;
use sonda_core::power::Awake;
use sonda_core::{Error, Result};

use crate::context::Ctx;

/// Says whether the computer will stay awake by itself. The lid must stay open.
fn tell_awake(awake: &mut Awake) {
    let text = if awake.is_on() {
        tr(
            "The Mac stays awake while recording. THE LID MUST STAY OPEN.",
            "Mac ostaje budan dok snimanje traje. POKLOPAC MORA OSTATI OTVOREN.",
        )
    } else {
        tr(
            "Turn off sleep on this computer yourself while recording.",
            "Sam isključi spavanje računala dok snimanje traje.",
        )
    };
    println!("{text}");
}

fn show(value: Option<f64>) -> String {
    value
        .map(|x| format!("{x:.0}"))
        .unwrap_or_else(|| "?".into())
}

fn print_event(event: Event) {
    match event {
        Event::Recording { columns, path } => {
            let (recording, values) = (tr("Recording", "Snimam"), tr("values", "vrijednosti"));
            println!(
                "{recording} {} {values}: {}",
                columns.len(),
                columns.join(", ")
            );
            if let Some(path) = path {
                println!("{}: {}", tr("Recording to", "Snimam u"), path.display());
            }
        }
        // the command line asks for no rows
        Event::Row { .. } => {}
        Event::Connected { link } => {
            let how = tr(
                "recording. Stop with Ctrl+C",
                "snimanje radi. Zaustavljanje: Ctrl+C",
            );
            println!("{} ({link}) - {how}", tr("CONNECTED", "SPOJENO"));
        }
        Event::Status { rows, rate, latest } => {
            let (rpm, speed) = (show(latest.rpm), show(latest.speed_kmh));
            let coolant = tr("coolant", "rashladna");
            let temp = show(latest.coolant_c);
            let label = tr("rows", "redova");
            println!(
                "{label} {rows:>6}  {rate:4.1}/s  rpm {rpm}  km/h {speed}  {coolant} {temp} C"
            );
        }
        Event::NoConnection(error) => {
            let retry = tr(
                "Retrying every 2 seconds, nothing needs to be touched...",
                "Pokušavam ponovno svake 2 sekunde, ne treba ništa dirati...",
            );
            println!("{}: {error}\n  {retry}", tr("NO CONNECTION", "NEMA VEZE"));
        }
    }
}

pub fn run(ctx: &Ctx, hz: f64, duration: Option<f64>) -> Result<ExitCode> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))
        .map_err(|e| Error::Io(format!("cannot install the Ctrl+C handler: {e}")))?;
    let mut awake = Awake::start();
    tell_awake(&mut awake);
    let plan = Plan::new(ctx.file_path("drive", "csv"), hz, duration);
    let Some(summary) = drive::run(&ctx.options, &plan, &stop, &mut print_event)? else {
        let nothing = tr(
            "Stopped before anything was recorded.",
            "Zaustavljeno prije nego što je išta snimljeno.",
        );
        println!("\n{nothing}");
        return Ok(ExitCode::FAILURE);
    };
    let stopped = tr("Recording stopped. Rows", "Snimanje zaustavljeno. Redova");
    let connections = tr("connections", "spajanja");
    println!(
        "\n{stopped}: {}, {connections}: {}",
        summary.rows, summary.connections
    );
    if let Some(path) = summary.path {
        println!("{}: {}", tr("File", "Datoteka"), path.display());
    }
    Ok(ExitCode::SUCCESS)
}
