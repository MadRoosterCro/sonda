//! `sonda sweep`: which data identifiers a module answers.

use std::io::Write;
use std::ops::RangeInclusive;
use std::process::ExitCode;
use std::sync::atomic::Ordering;

use sonda_core::i18n::tr;
use sonda_core::sweep::{sweep, sweep_csv, Span};
use sonda_core::{Error, Result};

use crate::context::{stop_on_ctrl_c, Ctx};

/// The progress line is redrawn once per this many identifiers.
const REPORT_EVERY: u16 = 0x10;

fn report(did: u16, found: usize) {
    if did.is_multiple_of(REPORT_EVERY) {
        print!("\r0x{did:04X}  {found} {}", tr("found", "nađeno"));
        let _ = std::io::stdout().flush();
    }
}

pub fn run(ctx: &Ctx, module: u8, range: RangeInclusive<u16>) -> Result<ExitCode> {
    if range.is_empty() {
        let hint = tr(
            "--from must not be above --to.",
            "--from ne smije biti veći od --to.",
        );
        eprintln!("{hint}");
        return Ok(ExitCode::FAILURE);
    }
    let stop = stop_on_ctrl_c()?;
    let mut session = ctx.connect_or_hint()?;
    let hide = match ctx.options.hide_vin {
        true => session.best_vin()?,
        false => None,
    };
    let mut found = Vec::new();
    let from = *range.start();
    let mut span = Span {
        module,
        from,
        to: from,
    };
    let go_on = |did, count| {
        report(did, count);
        let on = !stop.load(Ordering::Relaxed);
        // the last identifier asked, so a sweep that ends early says how far it got
        span.to = if on { did } else { span.to };
        on
    };
    let outcome = sweep(&mut session.car, module, range, &mut found, go_on);
    let kept = tr("identifiers kept", "adresa zapisano");
    println!("\r{} {kept}", found.len());
    if !found.is_empty() {
        let path = ctx.file_path(&format!("sweep_{module:02X}"), "csv");
        ctx.save(&path, &sweep_csv(&found, &span, hide.as_deref()))?;
        println!("{} {}", tr("Saved:", "Spremljeno:"), path.display());
    }
    match outcome {
        Ok(()) | Err(Error::Stopped) => Ok(ExitCode::SUCCESS),
        Err(e) => Err(e),
    }
}
