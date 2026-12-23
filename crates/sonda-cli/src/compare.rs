//! `sonda compare`: what differs between two saved sweeps.

use std::path::Path;
use std::process::ExitCode;

use sonda_core::files::output_path;
use sonda_core::i18n::tr;
use sonda_core::sweep::{changes, changes_csv};
use sonda_core::{Error, Result};

use crate::context::Ctx;

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| Error::Io(format!("{}: {e}", path.display())))
}

/// How a file of simulated data is named.
const SIM_MARK: &str = "_SIM_";

fn simulated(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.to_string_lossy().contains(SIM_MARK))
}

pub fn run(ctx: &Ctx, before: &Path, after: &Path) -> Result<ExitCode> {
    let found = changes(&read(before)?, &read(after)?)?;
    let differ = tr("identifiers differ", "adresa se razlikuje");
    println!("{} {differ}", found.len());
    if !found.is_empty() {
        let sim = simulated(before) || simulated(after);
        let path = output_path(&ctx.out, "compare", sim, "csv");
        ctx.save(&path, &changes_csv(&found))?;
        println!("{} {}", tr("Saved:", "Spremljeno:"), path.display());
    }
    Ok(ExitCode::SUCCESS)
}
