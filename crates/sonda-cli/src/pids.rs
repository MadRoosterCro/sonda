//! `sonda pids`: which live values the engine module really provides.

use std::process::ExitCode;

use sonda_core::i18n::tr;
use sonda_core::pids::{round2, Pid};
use sonda_core::record::{find_engine, missing, probe, Signal};
use sonda_core::uds::hex;
use sonda_core::Result;

use crate::context::Ctx;

fn print_signal(signal: &Signal) {
    let values: Vec<String> = signal
        .pid
        .decode(&signal.sample)
        .into_iter()
        .map(|(column, value)| format!("{column}={}", round2(value)))
        .collect();
    let sure = signal.pid.verified_for(&signal.sample);
    let unverified = if sure { "" } else { " (?)" };
    println!(
        "0x{:02X}  {:<48}{:<7}{}   [{}]{unverified}",
        signal.pid.pid,
        signal.pid.label(),
        signal.method.name(),
        values.join(", "),
        hex(&signal.sample)
    );
}

pub fn run(ctx: &Ctx) -> Result<ExitCode> {
    let mut session = ctx.connect_or_hint()?;
    let Some(engine) = find_engine(&mut session.car)? else {
        println!(
            "{}",
            tr(
                "The engine module does not answer. Start the engine and try again.",
                "Računalo motora ne odgovara. Upali motor i pokušaj ponovno.",
            )
        );
        return Ok(ExitCode::FAILURE);
    };
    println!(
        "{} 0x{engine:02X}",
        tr("Engine module at address", "Računalo motora na adresi")
    );
    let signals = probe(&mut session.car, engine)?;
    println!(
        "\n{:<6}{:<48}{:<7}{}",
        "PID",
        tr("description", "opis"),
        tr("method", "metoda"),
        tr("sample values   [raw]", "primjer vrijednosti   [sirovo]")
    );
    signals.iter().for_each(print_signal);
    let label = |p: &&Pid| format!("0x{:02X} {}", p.pid, p.label());
    let missing: Vec<String> = missing(&signals).iter().map(label).collect();
    println!(
        "\n{} ({}):",
        tr("Not provided by this car", "Ovaj auto ne daje"),
        missing.len()
    );
    missing.iter().for_each(|m| println!("  {m}"));
    println!(
        "\n{}",
        tr(
            "(?) marks composite values whose byte layout was not confirmed on a real car.",
            "(?) označava složene vrijednosti čiji raspored bajtova nije potvrđen na autu.",
        )
    );
    Ok(ExitCode::SUCCESS)
}
