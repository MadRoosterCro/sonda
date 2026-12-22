//! What the last saved fault report of the same car held, so the window can mark
//! the faults that were not there before. It only reads Sonda's own saved reports.

use std::collections::HashSet;
use std::path::Path;

use serde_json::{json, Value};

use crate::commands::stamp;

const PREFIX: &str = "faults_";
const SUFFIX: &str = ".json";
const MAX_REPORT_BYTES: u64 = 8 * 1024 * 1024;
/// How many saved reports are looked at before giving up on finding the same car.
const MAX_REPORTS: usize = 200;

/// What an earlier report held: the modules that were read, and their faults by
/// module address and code.
#[derive(Default)]
pub struct Seen {
    modules: HashSet<u64>,
    faults: HashSet<(u64, String)>,
}

// A module with a note did not give its faults, so nothing is known about it.
fn seen_in(report: &Value) -> Seen {
    let mut seen = Seen::default();
    for module in report["modules"].as_array().into_iter().flatten() {
        let Some(address) = module["address"].as_u64() else {
            continue;
        };
        if !module["note"].is_null() {
            continue;
        }
        seen.modules.insert(address);
        for fault in module["faults"].as_array().into_iter().flatten() {
            if let Some(code) = fault["code"].as_str() {
                seen.faults.insert((address, code.to_string()));
            }
        }
    }
    seen
}

fn load(path: &Path) -> Option<Value> {
    if std::fs::metadata(path).ok()?.len() > MAX_REPORT_BYTES {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

// A hidden chassis number keeps only the part that cars of one model share.
fn hidden(vin: &str) -> bool {
    vin.contains('*')
}

// Whether `old` could be a report of the car with this full chassis number.
fn may_be_same(old: &str, vin: &str) -> bool {
    let shown = old.trim_end_matches('*');
    old == vin || (hidden(old) && !shown.is_empty() && vin.starts_with(shown))
}

/// What the newest saved report of the same car held, simulated or real like
/// `report`. `None` when the car cannot be told apart for sure: the chassis number is
/// missing or hidden, in this report or in the newest one that could be this car.
pub fn last_read(out: &Path, report: &Value) -> Option<Seen> {
    let vin = report["vin"].as_str().filter(|vin| !hidden(vin))?;
    let mut names: Vec<String> = std::fs::read_dir(out)
        .ok()?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with(PREFIX) && name.ends_with(SUFFIX))
        .collect();
    // the time stamp ends the name, so the newest report comes first
    names.sort_by(|a, b| stamp(b, PREFIX).cmp(stamp(a, PREFIX)));
    let newest = names
        .iter()
        .take(MAX_REPORTS)
        .filter_map(|name| load(&out.join(name)))
        .find(|old| {
            let same = old["vin"].as_str().is_some_and(|v| may_be_same(v, vin));
            same && old["simulation"] == report["simulation"]
        })?;
    (newest["vin"] == vin).then(|| seen_in(&newest))
}

/// Sets `new` on the faults of every module that `seen` had read: true when the
/// fault was not there. Faults of a module it had not read stay unmarked.
pub fn mark_new(report: &mut Value, seen: &Seen) {
    for module in report["modules"].as_array_mut().into_iter().flatten() {
        let Some(address) = module["address"].as_u64() else {
            continue;
        };
        if !seen.modules.contains(&address) {
            continue;
        }
        for fault in module["faults"].as_array_mut().into_iter().flatten() {
            let known = fault["code"]
                .as_str()
                .is_some_and(|code| seen.faults.contains(&(address, code.to_string())));
            fault["new"] = json!(!known);
        }
    }
}
