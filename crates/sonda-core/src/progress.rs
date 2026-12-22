//! How far a slow read has come, for front ends to show.

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::transport::Car;
use crate::uds::{module_name, scan_modules_while};

/// Addresses the module scan tries: 0x01 to 0xEF.
pub const SCAN_LAST: u8 = 0xEF;

#[derive(Debug, Clone, PartialEq)]
pub enum Progress {
    /// The scan tried `address` and has found `found` modules so far.
    Scan {
        address: u8,
        found: usize,
    },
    ScanDone,
    /// Module `index` (from 0) of `total` is about to be read.
    Reading {
        address: u8,
        index: usize,
        total: usize,
    },
    /// Module `done` of `total` was read. `summary` says what came back.
    Read {
        address: u8,
        done: usize,
        total: usize,
        summary: String,
    },
}

/// Scans for modules and reports every address tried. Ends with [`Error::Stopped`]
/// when `progress` says not to go on, during the scan or at its end.
pub fn scan_reported(
    car: &mut Car,
    progress: &mut impl FnMut(Progress) -> bool,
) -> Result<Vec<u8>> {
    let mut going = true;
    let found = scan_modules_while(car, |address, found| {
        going = progress(Progress::Scan { address, found });
        going
    })?;
    if !going || !progress(Progress::ScanDone) {
        return Err(Error::Stopped);
    }
    Ok(found)
}

/// Reads the modules at `addresses` one after another with `read`, which gives what
/// was read and a few words about it. Every module is announced before it is read,
/// and the read ends with [`Error::Stopped`] when `progress` says no to that. What
/// `progress` answers to a finished module is not looked at.
pub fn read_each<T>(
    addresses: &[u8],
    progress: &mut impl FnMut(Progress) -> bool,
    mut read: impl FnMut(u8) -> Result<(T, String)>,
) -> Result<Vec<T>> {
    let total = addresses.len();
    let mut modules = Vec::new();
    for (index, &address) in addresses.iter().enumerate() {
        let next = Progress::Reading {
            address,
            index,
            total,
        };
        if !progress(next) {
            return Err(Error::Stopped);
        }
        let (module, summary) = read(address)?;
        modules.push(module);
        progress(Progress::Read {
            address,
            done: index + 1,
            total,
            summary,
        });
    }
    Ok(modules)
}

impl Progress {
    /// The line a terminal shows for this step.
    pub fn text(&self) -> String {
        match self {
            Progress::Scan { address, found } => format!(
                "\r  0x{address:02X}   {}: {found}",
                tr("modules found", "pronađeno modula")
            ),
            Progress::ScanDone => "\n".into(),
            Progress::Reading { .. } => String::new(),
            Progress::Read {
                address, summary, ..
            } => {
                format!(
                    "  0x{address:02X} {:<30} {summary}\n",
                    module_name(*address)
                )
            }
        }
    }
}
