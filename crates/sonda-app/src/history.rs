//! What the last saved report of the same car held, so the window can mark the faults
//! that were not there before and the modules whose software is not what it was. It
//! only reads Sonda's own saved reports.

use std::collections::HashSet;
use std::path::Path;

use serde_json::{json, Value};

use sonda_core::uds::{module_name, vin_shown};

use crate::commands::stamp;

const FAULTS: &str = "faults_";
const VERSIONS: &str = "versions_";
const SUFFIX: &str = ".json";
const MAX_REPORT_BYTES: u64 = 8 * 1024 * 1024;
/// How many saved reports are looked at before giving up on finding the same car.
const MAX_REPORTS: usize = 200;

/// What an earlier report held: the modules that were read, and their faults by
/// module address and code. `known` are those modules and the ones that report
/// did not reach when its connection dropped, so the read after a dropped one is
/// still compared with the whole car. A module that merely gave no answer is not
/// among them: it is missed in the next read only.
#[derive(Default)]
pub struct Seen {
    modules: HashSet<u64>,
    known: HashSet<u64>,
    faults: HashSet<(u64, String)>,
}

// A module with a note did not give its faults, so nothing is known about it.
fn seen_in(report: &Value) -> Seen {
    let mut seen = Seen::default();
    for module in report["modules"].as_array().into_iter().flatten() {
        let Some(address) = module["address"].as_u64() else {
            continue;
        };
        if module["unreached"] == true {
            seen.known.insert(address);
        }
        if !module["note"].is_null() {
            continue;
        }
        seen.modules.insert(address);
        seen.known.insert(address);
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
    vin_shown(vin) != vin
}

// Whether `old` could be a report of the car with this full chassis number.
fn may_be_same(old: &str, vin: &str) -> bool {
    let shown = vin_shown(old);
    old == vin || (hidden(old) && !shown.is_empty() && vin.starts_with(shown))
}

/// What the newest saved fault report of the same car held.
pub fn last_read(out: &Path, report: &Value) -> Option<Seen> {
    earlier(out, FAULTS, report).first().map(seen_in)
}

/// The saved software reports of the same car, newest first.
pub fn earlier_versions(out: &Path, report: &Value) -> Vec<Value> {
    earlier(out, VERSIONS, report)
}

/// The saved reports of the same car among the files named `prefix`, newest first,
/// simulated or real like `report`. It ends at the first report whose car cannot be
/// told apart for sure, and is empty when this report's chassis number is missing or
/// hidden.
fn earlier(out: &Path, prefix: &str, report: &Value) -> Vec<Value> {
    let Some(vin) = report["vin"].as_str().filter(|vin| !hidden(vin)) else {
        return Vec::new();
    };
    let named = |name: &String| name.starts_with(prefix) && name.ends_with(SUFFIX);
    let listed = std::fs::read_dir(out).into_iter().flatten();
    let names = listed.filter_map(|entry| entry.ok()?.file_name().into_string().ok());
    let mut names: Vec<String> = names.filter(named).collect();
    // the time stamp ends the name, so the newest report comes first
    names.sort_by(|a, b| stamp(b, prefix).cmp(stamp(a, prefix)));
    let could_be = |old: &Value| {
        let same = old["vin"].as_str().is_some_and(|v| may_be_same(v, vin));
        same && old["simulation"] == report["simulation"]
    };
    let loaded = names
        .iter()
        .take(MAX_REPORTS)
        .filter_map(|name| load(&out.join(name)));
    loaded
        .filter(could_be)
        .take_while(|old| old["vin"] == vin)
        .collect()
}

// The date and units of a module, when its software list was read and understood.
fn listed(module: &Value) -> Option<(&Value, &Value)> {
    let read = module["note"].is_null() && module["layout_confirmed"] == true;
    read.then_some((&module["date"], &module["units"]))
}

// The calibration id and its check number, when the module gave either.
fn calibration(module: &Value) -> Option<(&Value, &Value)> {
    let given = |list: &Value| list.as_array().is_some_and(|items| !items.is_empty());
    let any = given(&module["calid"]) || given(&module["cvn"]);
    any.then_some((&module["calid"], &module["cvn"]))
}

// Whether the software differs between two reads of one module, by whatever both
// reads hold. `None` when they have nothing in common to compare.
fn differs(before: &Value, now: &Value) -> Option<bool> {
    let list = listed(before).zip(listed(now)).map(|(old, new)| old != new);
    let check = calibration(before)
        .zip(calibration(now))
        .map(|(old, new)| old != new);
    match (list, check) {
        (None, None) => None,
        (list, check) => Some(list == Some(true) || check == Some(true)),
    }
}

fn modules_of(report: &Value) -> impl Iterator<Item = &Value> {
    report["modules"].as_array().into_iter().flatten()
}

/// Sets `changed` on every module that an earlier report can be compared with: true
/// when its programming date, software units, calibration id or check number are not
/// what they were, with the earlier date in `date_before` when both dates were read.
/// Each module is set against the newest report in `earlier`, newest first, that
/// read it; a module none of them read stays unmarked.
pub fn mark_changed(report: &mut Value, earlier: &[Value]) {
    for module in report["modules"].as_array_mut().into_iter().flatten() {
        let same = |before: &&Value| before["address"] == module["address"];
        let seen = earlier.iter().flat_map(modules_of).filter(same);
        let found = seen.filter_map(|before| Some((before, differs(before, module)?)));
        let Some((before, changed)) = found.take(1).next() else {
            continue;
        };
        module["changed"] = json!(changed);
        if changed && listed(before).is_some() && listed(module).is_some() {
            module["date_before"] = before["date"].clone();
        }
    }
}

// The address of a module that gave its faults, and of any other its address alone.
fn address_of(module: &Value) -> Option<(u64, bool)> {
    Some((module["address"].as_u64()?, module["note"].is_null()))
}

/// Writes `incomplete` into a fault report that is not the whole car: the connection
/// dropped, or a module that gave its faults in the read before, `seen`, did not now.
/// It holds `dropped`, how many modules `answered` now and `before` (null without an
/// earlier read), and the `silent` ones by address with their names: those of
/// before that are missing now, and those the read did not reach.
pub fn mark_incomplete(report: &mut Value, seen: Option<&Seen>) {
    let modules: Vec<(u64, bool)> = modules_of(report).filter_map(address_of).collect();
    let answered = |address: &u64| modules.contains(&(*address, true));
    let unreached = |module: &&Value| module["unreached"] == true;
    let mut silent: Vec<u64> = modules_of(report)
        .filter(unreached)
        .filter_map(|module| module["address"].as_u64())
        .collect();
    let dropped = report["dropped"] == true;
    let before = seen.map(|seen| &seen.known);
    silent.extend(before.into_iter().flatten().filter(|a| !answered(a)));
    silent.sort_unstable();
    silent.dedup();
    if silent.is_empty() && !dropped {
        return;
    }
    let named = |address: &u64| {
        let name = u8::try_from(*address).map(module_name).unwrap_or_default();
        json!({ "address": address, "name": name })
    };
    report["incomplete"] = json!({
        "dropped": dropped,
        "answered": modules.iter().filter(|module| module.1).count(),
        "before": before.map(HashSet::len),
        "silent": silent.iter().map(named).collect::<Vec<Value>>(),
    });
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

#[cfg(test)]
mod tests {
    use super::*;

    fn module(address: u64, date: &str, cvn: &str) -> Value {
        json!({
            "address": address, "date": date, "layout_confirmed": true,
            "units": [{"class": "SWFL", "id": "0001", "version": "1.2.3"}],
            "calid": ["CAL"], "cvn": [cvn],
        })
    }

    fn marked(now: Value, earlier: &[Value]) -> Value {
        let mut report = json!({ "modules": [now] });
        mark_changed(&mut report, earlier);
        report["modules"][0].clone()
    }

    fn report(modules: Value) -> Value {
        json!({ "modules": modules })
    }

    fn fault_module(address: u64, note: Option<&str>) -> Value {
        json!({ "address": address, "faults": [], "note": note })
    }

    #[test]
    fn a_silent_module_is_missed_in_one_read_and_an_unreached_one_in_the_next_too() {
        let whole = seen_in(&report(json!([
            fault_module(16, None),
            fault_module(18, None)
        ])));
        let mut partial = report(json!([fault_module(16, None)]));
        mark_incomplete(&mut partial, Some(&whole));
        let gone = json!([{ "address": 18, "name": module_name(18) }]);
        assert_eq!(partial["incomplete"]["silent"], gone);
        // read again with the same module missing: it was missed once, and is not again
        let mut second = report(json!([fault_module(16, None)]));
        mark_incomplete(&mut second, Some(&seen_in(&partial)));
        assert!(second.get("incomplete").is_none());
        // but a module the read before did not reach is still expected in the next
        let mut cut_off = fault_module(18, Some("dropped"));
        cut_off["unreached"] = json!(true);
        let after_drop = seen_in(&report(json!([fault_module(16, None), cut_off])));
        let mut third = report(json!([fault_module(16, None)]));
        mark_incomplete(&mut third, Some(&after_drop));
        assert_eq!(third["incomplete"]["before"], 2);
        assert_eq!(third["incomplete"]["silent"], gone);
    }

    #[test]
    fn a_read_is_incomplete_when_a_module_of_the_last_read_is_missing_or_unreached() {
        let before = seen_in(&report(json!([
            fault_module(16, None),
            fault_module(18, None),
            fault_module(41, None),
            fault_module(96, Some("no response to the fault read")),
        ])));
        // the same modules again: nothing is noted, with or without an earlier read
        let mut whole = report(json!([
            fault_module(16, None),
            fault_module(18, None),
            fault_module(41, None),
        ]));
        mark_incomplete(&mut whole, Some(&before));
        mark_incomplete(&mut whole, None);
        assert!(whole.get("incomplete").is_none());
        // one is gone and one answers the scan only: both gave their faults before
        let mut partial = report(json!([
            fault_module(16, None),
            fault_module(41, Some("no response to the fault read")),
            fault_module(96, Some("no response to the fault read")),
        ]));
        mark_incomplete(&mut partial, Some(&before));
        assert_eq!(
            partial["incomplete"],
            json!({
                "dropped": false, "answered": 1, "before": 3,
                "silent": [
                    { "address": 18, "name": module_name(18) },
                    { "address": 41, "name": module_name(41) },
                ],
            })
        );
        // a first read knows of no module that is missing
        let mut first = report(partial["modules"].clone());
        mark_incomplete(&mut first, None);
        assert!(first.get("incomplete").is_none());
        // a dropped connection is told on a first read too, with what it did not reach
        let mut unreached = fault_module(18, Some("dropped"));
        unreached["unreached"] = json!(true);
        let mut dropped = report(json!([fault_module(16, None), unreached]));
        dropped["dropped"] = json!(true);
        mark_incomplete(&mut dropped, None);
        assert_eq!(
            dropped["incomplete"],
            json!({
                "dropped": true, "answered": 1, "before": null,
                "silent": [{ "address": 18, "name": module_name(18) }],
            })
        );
        // a connection that dropped inside the last module left none unreached
        let mut cut = report(json!([fault_module(16, None)]));
        cut["dropped"] = json!(true);
        mark_incomplete(&mut cut, None);
        let note = json!({ "dropped": true, "answered": 1, "before": null, "silent": [] });
        assert_eq!(cut["incomplete"], note);
    }

    #[test]
    fn a_check_number_that_differs_marks_the_module_though_the_date_stands() {
        let old = [report(json!([module(18, "2023-04-24", "AAAA")]))];
        let same = marked(module(18, "2023-04-24", "AAAA"), &old);
        assert_eq!(same["changed"], false);
        assert!(same.get("date_before").is_none());
        let tuned = marked(module(18, "2023-04-24", "BBBB"), &old);
        assert_eq!(tuned["changed"], true);
        assert_eq!(tuned["date_before"], "2023-04-24");
        let dated = marked(module(18, "2026-02-24", "AAAA"), &old);
        assert_eq!(
            (&dated["changed"], &dated["date_before"]),
            (&json!(true), &json!("2023-04-24"))
        );
    }

    #[test]
    fn a_software_list_that_was_not_understood_is_not_compared() {
        let old = [report(json!([module(18, "2023-04-24", "AAAA")]))];
        let mut odd = module(18, "2001-01-01", "AAAA");
        odd["layout_confirmed"] = json!(false);
        odd["units"] = json!([]);
        // the check number is the same, and the odd list says nothing
        let now = marked(odd.clone(), &old);
        assert_eq!(now["changed"], false);
        assert!(now.get("date_before").is_none());
        // with no check number either, there is nothing to compare
        odd["calid"] = json!([]);
        odd["cvn"] = json!(null);
        assert!(marked(odd, &old).get("changed").is_none());
        // a module that refused its software list is still known by its check number
        let mut refused = module(18, "2023-04-24", "BBBB");
        refused["note"] = json!("refused");
        let now = marked(refused, &old);
        assert_eq!(now["changed"], true);
        assert!(now.get("date_before").is_none());
    }

    #[test]
    fn each_module_is_set_against_the_newest_read_that_covered_it() {
        let mut silent = module(18, "2023-04-24", "AAAA");
        silent["note"] = json!("no response");
        silent["calid"] = json!(null);
        silent["cvn"] = json!(null);
        // newest first: a read without the gearbox, then one that had it
        let earlier = [
            report(json!([silent, module(16, "2026-02-24", "CCCC")])),
            report(json!([module(18, "2023-04-24", "AAAA")])),
        ];
        let gearbox = marked(module(18, "2027-01-15", "AAAA"), &earlier);
        assert_eq!(gearbox["changed"], true);
        assert_eq!(gearbox["date_before"], "2023-04-24");
        // the newest read that covered a module wins over an older one
        let both = [
            report(json!([module(18, "2027-01-15", "AAAA")])),
            report(json!([module(18, "2023-04-24", "AAAA")])),
        ];
        assert_eq!(
            marked(module(18, "2027-01-15", "AAAA"), &both)["changed"],
            false
        );
        assert!(marked(module(99, "2027-01-15", "AAAA"), &both)
            .get("changed")
            .is_none());
        assert!(marked(module(18, "2027-01-15", "AAAA"), &[])
            .get("changed")
            .is_none());
    }
}
