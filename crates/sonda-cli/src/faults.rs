//! `sonda faults`: read the fault memory of every module and save a report.

use std::io::Write;
use std::process::ExitCode;

use serde_json::json;
use sonda_core::faults::{count, read_all, report};
use sonda_core::i18n::tr;
use sonda_core::transport::ENGINE;
use sonda_core::uds::read_vin;
use sonda_core::Result;

use crate::context::{pretty, Ctx};

pub fn run(ctx: &Ctx) -> Result<ExitCode> {
    let mut session = ctx.connect_or_hint()?;
    println!(
        "{} ({}, {}). {}",
        tr("Connected", "Spojeno"),
        session.car.link_name(),
        session.address,
        tr(
            "Looking for modules (up to a minute)...",
            "Tražim module (do oko minute)..."
        )
    );
    let modules = read_all(&mut session.car, |text| {
        print!("{text}");
        let _ = std::io::stdout().flush();
    })?;
    let vin = match session.vin.clone() {
        Some(v) => Some(v),
        None => read_vin(&mut session.car, ENGINE)?,
    };
    let result = json!({
        "time": sonda_core::clock::iso_seconds(),
        "vin": ctx.vin(vin.as_deref()),
        "link": session.car.link_name(),
        "simulation": ctx.sim,
        "total_faults": count(&modules),
        "modules": modules,
    });
    let text = report(&result);
    let (json_path, text_path) = (
        ctx.file_path("faults", "json"),
        ctx.file_path("faults", "txt"),
    );
    ctx.save(&json_path, &pretty(&result))?;
    ctx.save(&text_path, &text)?;
    println!("\n{text}");
    println!(
        "{}: {}  {}",
        tr("Saved", "Spremljeno"),
        json_path.display(),
        text_path.display()
    );
    if result["modules"].as_array().is_some_and(Vec::is_empty) {
        println!(
            "{}",
            tr(
                "No module answered. Is the ignition on?",
                "Nijedan modul nije odgovorio. Je li kontakt upaljen?",
            )
        );
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
