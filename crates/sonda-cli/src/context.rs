//! What every command shares: how to connect and where to save.

use std::path::{Path, PathBuf};
use std::time::Duration;

use sonda_core::files::{output_path, save};
use sonda_core::i18n::tr;
use sonda_core::session::{Options, Session};
use sonda_core::Result;

pub struct Ctx {
    pub options: Options,
    pub out: PathBuf,
}

impl Ctx {
    /// Connects, and says what to run first when the car is not reachable.
    pub fn connect_or_hint(&self) -> Result<Session> {
        self.options
            .connect(Duration::from_secs(3))
            .inspect_err(|_| {
                eprintln!(
                    "{}",
                    tr("First run:   sonda check", "Prvo pokreni:   sonda check")
                );
            })
    }

    pub fn vin_text(&self, vin: Option<&str>) -> String {
        let missing = || tr("(not received)", "(nije dobiven)").to_string();
        self.options.vin(vin).unwrap_or_else(missing)
    }

    pub fn file_path(&self, kind: &str, extension: &str) -> PathBuf {
        output_path(&self.out, kind, self.options.sim, extension)
    }

    pub fn save(&self, path: &Path, content: &str) -> Result<()> {
        save(path, content)
    }
}

pub fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}
