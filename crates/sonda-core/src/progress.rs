//! How far a slow read has come, for front ends to show.

use crate::i18n::tr;
use crate::uds::module_name;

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
