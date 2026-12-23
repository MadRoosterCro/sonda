//! `sonda faults`: read the fault memory of every module and save a report.

use std::io::Write;
use std::process::ExitCode;

use sonda_core::faults::{collect, report};
use sonda_core::i18n::tr;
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
    let result = collect(&mut session, &ctx.options, |step| {
        print!("{}", step.text());
        let _ = std::io::stdout().flush();
        true
    })?;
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
    if result["dropped"] == true {
        println!(
            "{}",
            tr(
                "The connection dropped during the read. The report is incomplete.",
                "Veza je pukla usred čitanja. Izvještaj je nepotpun.",
            )
        );
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
