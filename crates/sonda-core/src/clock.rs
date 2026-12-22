//! Local wall-clock timestamps for file names and records.

use chrono::Local;

/// `2026-12-22T13:05:09` in local time.
pub fn iso_seconds() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

/// `2026-12-22T13:05:09.123` in local time.
pub fn iso_millis() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S%.3f").to_string()
}

/// `20261222_130509`, for file names.
pub fn file_stamp() -> String {
    Local::now().format("%Y%m%d_%H%M%S").to_string()
}
