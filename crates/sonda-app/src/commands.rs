//! What the window can ask for. Each function connects, reads, and returns JSON.

use std::net::Ipv4Addr;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};
use sonda_core::analysis;
use sonda_core::discovery::ProtocolChoice;
use sonda_core::drive::{self, Event, Plan};
use sonda_core::files::{output_path, save};
use sonda_core::i18n::{detect_lang, set_lang, tr};
use sonda_core::net::local_interfaces;
use sonda_core::pids::{by_pid, round2, Pid};
use sonda_core::progress::{Progress, SCAN_LAST};
use sonda_core::record::{find_engine, missing, probe, Signal};

use sonda_core::session::{through_adapter, AdapterFailure, Options, Session};
use sonda_core::uds::{hex, mask_vin, module_name};
use sonda_core::versions::{verdict_of, Verdict};
use sonda_core::wheel::{self, Car};
use sonda_core::{cars, faults, versions};

use crate::export;
use crate::history;
use crate::recordings;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);

/// Settings the window sends with every request.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub sim: bool,
    pub hide_vin: bool,
    pub lang: String,
    pub ip: Option<String>,
    /// The serial device of an OBD adapter to go through, in place of the cable.
    pub adapter: Option<String>,
}

type Reply = Result<Value, String>;

fn text(e: sonda_core::Error) -> String {
    e.to_string()
}

fn options(request: &Request) -> Result<Options, String> {
    let ip = match request
        .ip
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(s) => Some(
            s.parse::<Ipv4Addr>()
                .map_err(|_| format!("not an IPv4 address: {s}"))?,
        ),
        None => None,
    };
    let (sim, hide_vin) = (request.sim, request.hide_vin);
    Ok(Options {
        sim,
        ip,
        protocol: ProtocolChoice::Auto,
        hide_vin,
        // the simulated car needs no adapter. An adapter with no device named is
        // still an adapter: the cable is never tried in its place
        adapter: request
            .adapter
            .as_deref()
            .map(str::trim)
            .filter(|_| !sim)
            .map(str::to_string),
    })
}

fn connect(request: &Request) -> Result<(Options, Session), String> {
    set_lang(detect_lang(Some(&request.lang)));
    let options = options(request)?;
    let session = options.connect(CONNECT_TIMEOUT).map_err(text)?;
    Ok((options, session))
}

// A failed connection through an adapter as the window gets it: the step, what
// was said (the system's own words when it would not open the device), and for
// such a device the reason.
fn adapter_failure(failed: &AdapterFailure) -> Value {
    let refused = failed.refused.as_ref();
    let text = refused.map_or_else(|| failed.error.to_string(), |said| said.system.clone());
    json!({
        "step": failed.step.name(),
        "text": text,
        "reason": refused.map(|said| said.reason),
    })
}

pub fn check(request: &Request) -> Reply {
    set_lang(detect_lang(Some(&request.lang)));
    let options = options(request)?;
    let mut session = match &options.adapter {
        // through an adapter the window is told which step failed
        Some(device) => match through_adapter(device) {
            Ok(session) => session,
            Err(failed) => return Ok(json!({ "adapterFailed": adapter_failure(&failed) })),
        },
        None => options.connect(CONNECT_TIMEOUT).map_err(text)?,
    };
    let id = match session.identify() {
        Ok(id) => id,
        // the car was reached, so say where, and that reading from it failed
        Err(error) => return Ok(reached_json(&session, &error.to_string())),
    };
    let both = id.vin_gateway.is_some() && id.vin_engine.is_some();
    // looked up before the VIN is hidden; only the car's name and figures go on
    let vin = id.vin_engine.as_deref().or(id.vin_gateway.as_deref());
    let known = vin.and_then(cars::find).map(|car| car.json());
    Ok(json!({
        "car": known,
        "link": id.link,
        "address": id.address,
        "vinGateway": options.vin(id.vin_gateway.as_deref()),
        "vinEngine": options.vin(id.vin_engine.as_deref()),
        "engineAnswers": id.engine_answers,
        "vinMismatch": both && id.vin_gateway != id.vin_engine,
    }))
}

/// The network adapters the ENET cable could be on: those with a 169.254.x.x address.
/// The simulated car needs none, so it gets an empty list.
pub fn adapters(sim: bool) -> Value {
    let found = if sim { Vec::new() } else { local_interfaces() };
    let list: Vec<Value> = found
        .iter()
        .map(|adapter| json!({ "name": adapter.name, "ip": adapter.ip.to_string() }))
        .collect();
    json!(list)
}

/// The serial devices an OBD adapter could be behind. Nothing is opened, and the
/// simulated car needs none.
pub fn serial_devices(sim: bool) -> Value {
    let found = if sim {
        Vec::new()
    } else {
        sonda_core::serial::devices()
    };
    let list: Vec<Value> = found
        .iter()
        .map(|device| json!({ "path": device.path, "name": device.name, "kind": device.kind }))
        .collect();
    json!(list)
}

fn reached_json(session: &Session, failed: &str) -> Value {
    json!({
        "link": session.car.link_name(),
        "address": session.address,
        "failed": failed,
    })
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

// The name a file of this kind gets now, without a folder.
/// The file of what differs between a software read and the one before it. It does
/// not start like the reads themselves, so it is never taken for one.
const CHANGES_FILE: &str = "software_changes";

fn file_named(kind: &str, sim: bool, extension: &str) -> String {
    recordings::file_name(&output_path(Path::new(""), kind, sim, extension))
}

fn file_json((name, content): &(String, String)) -> Value {
    json!({ "name": name, "content": content })
}

// What was read from the car is shown even when it cannot be saved, so a failed
// write is reported next to the data instead of replacing it. The answer names the
// saved files, when that was, why it stopped, and keeps the files that are not saved
// so they can be tried again without the car. `out` is the folder, or why there is none.
fn save_all(out: Result<&Path, &str>, files: &[(String, String)]) -> Value {
    let mut saved = Vec::new();
    let mut failure = out.err().map(str::to_string);
    for (name, content) in files {
        let Ok(out) = out else { break };
        let path = out.join(name);
        match save(&path, content) {
            Ok(()) => saved.push(path),
            Err(error) => {
                failure = Some(error.to_string());
                break;
            }
        }
    }
    let left: Vec<Value> = files[saved.len()..].iter().map(file_json).collect();
    json!({
        "saved": saved, "savedAt": sonda_core::clock::iso_seconds(),
        "saveError": failure, "unsaved": left,
    })
}

// Puts what `save_all` answered into the reply the window gets.
fn with_saved(mut reply: Value, saved: Value) -> Value {
    if let (Some(reply), Value::Object(saved)) = (reply.as_object_mut(), saved) {
        reply.extend(saved);
    }
    reply
}

/// Said when something else is reading from the car.
pub fn busy_text(lang: &str) -> String {
    set_lang(detect_lang(Some(lang)));
    tr(
        "something else is reading from the car; try again in a moment",
        "nešto drugo upravo čita iz auta; pokušaj ponovno za trenutak",
    )
    .into()
}

fn list_mut<'a>(data: &'a mut Value, at: &str) -> impl Iterator<Item = &'a mut Value> {
    let list = data.pointer_mut(at).and_then(Value::as_array_mut);
    list.into_iter().flatten()
}

fn hex_byte(value: &Value) -> Option<u8> {
    u8::from_str_radix(value.as_str()?, 16).ok()
}

fn reword_module(module: &mut Value) {
    let address = module["address"]
        .as_u64()
        .and_then(|a| u8::try_from(a).ok());
    if let Some(address) = address {
        module["name"] = json!(module_name(address));
    }
    for fault in list_mut(module, "/faults") {
        if let Some(status) = hex_byte(&fault["status"]) {
            fault["status_text"] = json!(faults::describe_status(status));
        }
    }
}

/// Words what a read returned in another language. Nothing is read from the car:
/// a module is named by its address, a status by its flags, a value by its number.
pub fn reword(lang: &str, mut data: Value) -> Value {
    set_lang(detect_lang(Some(lang)));
    for list in ["/report/modules", "/report/incomplete/silent"] {
        for module in list_mut(&mut data, list) {
            reword_module(module);
        }
    }
    for comparison in list_mut(&mut data, "/compared") {
        for module in list_mut(comparison, "/modules") {
            reword_module(module);
        }
    }
    for list in ["/signals", "/missing"] {
        for value in list_mut(&mut data, list) {
            if let Some(pid) = hex_byte(&value["pid"]).and_then(by_pid) {
                value["label"] = json!(pid.label());
            }
        }
    }
    data
}

/// Tries once more to save what an earlier read could not. `left` is the `unsaved`
/// part of that read's answer; a name that is not a plain file name is refused.
pub fn save_again(lang: &str, out: Result<&Path, &str>, left: &Value) -> Reply {
    set_lang(detect_lang(Some(lang)));
    let text = |file: &Value, key: &str| file[key].as_str().map(str::to_string);
    let files = left.as_array().map(Vec::as_slice).unwrap_or_default();
    let files: Option<Vec<(String, String)>> = files
        .iter()
        .map(|file| text(file, "name").zip(text(file, "content")))
        .collect();
    let files = files.filter(|files| files.iter().all(|(name, _)| recordings::is_file_name(name)));
    let Some(files) = files.filter(|files| !files.is_empty()) else {
        return Err(tr(
            "there is nothing left to save",
            "nema više ničega za spremiti",
        )
        .into());
    };
    Ok(save_all(out, &files))
}

// `module` is the one being read or just read, `done` how many are finished.
fn read_json(address: u8, module: usize, done: usize, total: usize) -> Value {
    json!({
        "phase": "read",
        "module": module,
        "done": done,
        "total": total,
        "name": module_name(address),
        "address": address,
    })
}

/// A step of a slow read, as the window gets it.
fn progress_json(step: &Progress) -> Value {
    match step {
        Progress::Scan { address, found } => {
            json!({ "phase": "scan", "done": address, "total": SCAN_LAST, "found": found })
        }
        Progress::ScanDone => json!({ "phase": "scan_done" }),
        Progress::Reading {
            address,
            index,
            total,
        } => read_json(*address, index + 1, *index, *total),
        Progress::Read {
            address,
            done,
            total,
            ..
        } => read_json(*address, *done, *done, *total),
    }
}

/// Reads all faults and saves the report as JSON and as text in `out`.
///
/// `emit` gets each step and returns whether to go on; a stopped read saves nothing.
/// When an earlier report of the same car is in `out`, each fault says if it is new.
/// In how many of an analysis' pulls a drop was found, or `None` when none of them
/// could be checked: that is not the same as none with a drop.
pub fn drops_found(pulls: &[Value]) -> Option<u64> {
    let state = |pull: &Value| pull["drop"]["state"].as_str().map(str::to_owned);
    let states: Vec<String> = pulls.iter().filter_map(state).collect();
    let checked = states.iter().any(|state| state != "unchecked");
    checked.then(|| states.iter().filter(|state| *state == "drop").count() as u64)
}

pub fn read_faults(request: &Request, out: &Path, emit: &mut dyn FnMut(Value) -> bool) -> Reply {
    let (options, mut session) = connect(request)?;
    let mut report =
        faults::collect(&mut session, &options, |step| emit(progress_json(&step))).map_err(text)?;
    let before = history::last_read(out, &report);
    // the files say it too when the read is not the whole car
    history::mark_incomplete(&mut report, before.as_ref());
    let files = [
        (file_named("faults", options.sim, "json"), pretty(&report)),
        (
            file_named("faults", options.sim, "txt"),
            faults::report(&report),
        ),
        (
            file_named("faults", options.sim, "csv"),
            export::faults(export::Style::of_language(), &report),
        ),
    ];
    let saved = save_all(Ok(out), &files);
    // the files keep the plain report; only the window is told what is new
    if let Some(seen) = before {
        history::mark_new(&mut report, &seen);
    }
    let silent = report["engine_silent"] == true;
    let reply = json!({ "report": report, "engineSilent": silent });
    Ok(with_saved(reply, saved))
}

fn verdict_json(verdict: &Verdict) -> Value {
    match verdict {
        Verdict::GearboxBeforeEngine { engine, gearbox } => {
            json!({ "kind": "gearbox_before_engine", "engine": engine, "gearbox": gearbox })
        }
        Verdict::SameDay(date) => json!({ "kind": "same_day", "engine": date, "gearbox": date }),
        Verdict::GearboxAfterEngine { engine, gearbox } => {
            json!({ "kind": "gearbox_after_engine", "engine": engine, "gearbox": gearbox })
        }
        Verdict::Unknown => json!({ "kind": "unknown" }),
    }
}

/// Reads versions and programming dates and saves the report as JSON in `out`.
pub fn read_versions(
    request: &Request,
    all: bool,
    out: &Path,
    emit: &mut dyn FnMut(Value) -> bool,
) -> Reply {
    let (options, mut session) = connect(request)?;
    let mut report = versions::collect(&mut session, &options, all, |step| {
        emit(progress_json(&step))
    })
    .map_err(text)?;
    let before = history::earlier_versions(out, &report);
    let compared = history::comparisons(&report, &before);
    let style = export::Style::of_language();
    let mut files = vec![
        (file_named("versions", options.sim, "json"), pretty(&report)),
        (
            file_named("versions", options.sim, "csv"),
            export::versions(style, &report),
        ),
    ];
    // what differs from the read before is kept beside the read, when there is one
    if let Some(newest) = compared.first() {
        let name = file_named(CHANGES_FILE, options.sim, "csv");
        files.push((name, export::changes(style, &report, newest)));
    }
    let saved = save_all(Ok(out), &files);
    // the file keeps the plain report; only the window is told what changed
    history::mark_changed(&mut report, &before);
    let modules = report["modules"].as_array().cloned().unwrap_or_default();
    let verdict = verdict_json(&verdict_of(&modules));
    let silent = report["engine_silent"] == true;
    let reply = json!({
        "report": report, "verdict": verdict, "engineSilent": silent, "compared": compared,
    });
    Ok(with_saved(reply, saved))
}

fn signal_json(signal: &Signal) -> Value {
    let values: Vec<Value> = signal
        .pid
        .decode(&signal.sample)
        .into_iter()
        .map(|(column, value)| {
            let unit = sonda_core::pids::unit_of(column);
            json!({ "column": column, "value": round2(value), "unit": unit })
        })
        .collect();
    json!({
        "pid": format!("{:02X}", signal.pid.pid),
        "label": signal.pid.label(),
        "method": signal.method.name(),
        "values": values,
        "raw": hex(&signal.sample),
        "verified": signal.pid.verified_for(&signal.sample),
    })
}

fn pid_json(pid: &&Pid) -> Value {
    json!({ "pid": format!("{:02X}", pid.pid), "label": pid.label() })
}

/// `out` is where the table of the values is saved, or why there is no such folder.
/// The values are shown either way.
pub fn read_pids(request: &Request, out: Result<&Path, &str>) -> Reply {
    let (options, mut session) = connect(request)?;
    let Some(engine) = find_engine(&mut session.car).map_err(text)? else {
        return Ok(json!({ "engine": null, "signals": [], "missing": [] }));
    };
    let signals = probe(&mut session.car, engine).map_err(text)?;
    let absent: Vec<Value> = missing(&signals).iter().map(pid_json).collect();
    let found: Vec<Value> = signals.iter().map(signal_json).collect();
    let reply = json!({ "engine": format!("{engine:02X}"), "signals": found, "missing": absent });
    let table = export::values(
        export::Style::of_language(),
        &sonda_core::clock::iso_seconds(),
        &reply,
    );
    let files = [(file_named("values", options.sim, "csv"), table)];
    Ok(with_saved(reply, save_all(out, &files)))
}

/// The time stamp in a saved file's name, whether the data was simulated or not.
pub(crate) fn stamp<'a>(name: &'a str, prefix: &str) -> &'a str {
    name.trim_start_matches(prefix).trim_start_matches("SIM_")
}

/// Charts for one recording in `out`: actual against commanded, with deviations.
/// `car` is what the user said about the car, if anything; with it the report also
/// carries a power estimate.
pub fn analyse_recording(
    lang: &str,
    hide_vin: bool,
    out: &Path,
    name: &str,
    car: Option<Car>,
) -> Reply {
    set_lang(detect_lang(Some(lang)));
    if !recordings::is_name(name) {
        return Err(tr("not a recording", "nije snimka").into());
    }
    let path = out.join(name);
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("{name}: {e}"))?
        .len();
    if size > recordings::MAX_BYTES {
        return Err(tr("the recording is too large", "snimka je prevelika").into());
    }
    let csv = std::fs::read_to_string(&path).map_err(|e| format!("{name}: {e}"))?;
    let mut report = analysis::analyse(&csv).map_err(text)?;
    report["name"] = json!(name);
    // a VIN noted in full is still hidden while the user asks for that
    if let (true, Some(vin)) = (hide_vin, report["vin"].as_str()) {
        report["vin"] = json!(mask_vin(vin));
    }
    report["car_known"] = json!(car.is_some());
    report["power"] = json!(car.map(|car| wheel::estimate(&csv, &car)));
    Ok(report)
}

/// The file name in the event that says a recording's file is open, if it is one.
pub fn recording_name(event: &Value) -> Option<String> {
    let path = event["path"]
        .as_str()
        .filter(|_| event["kind"] == "recording")?;
    let name = Path::new(path).file_name()?.to_str()?;
    recordings::is_name(name).then(|| name.to_string())
}

fn event_json(event: Event) -> Value {
    match event {
        Event::Recording {
            columns,
            path: Some(path),
        } => {
            let (given, absent) = sonda_core::pids::named(columns);
            json!({
                "kind": "recording",
                "columns": columns,
                "path": path,
                "tiles": sonda_core::analysis::tile_values(columns),
                "given": given,
                "absent": absent,
            })
        }
        // no file is kept: the values are only watched
        Event::Recording { columns, .. } => {
            json!({ "kind": "watching", "values": sonda_core::analysis::live_values(columns) })
        }
        Event::Row { t_s, values } => json!({ "kind": "row", "t": t_s, "values": values }),
        Event::Connected { link } => json!({ "kind": "connected", "link": link }),
        Event::Status { rows, rate, latest } => json!({
            "kind": "status",
            "rows": rows,
            "rate": round2(rate),
            "rpm": latest.rpm,
            "speedKmh": latest.speed_kmh,
            "coolantC": latest.coolant_c,
        }),
        Event::NoConnection(error) => {
            json!({ "kind": "no_connection", "message": error.to_string() })
        }
    }
}

/// What a running recording has said so far that a window loaded anew needs to show
/// it: whether the car is simulated, the event that opened it, the newest word on its
/// connection, its newest row, and how many rows there were.
#[derive(Default)]
pub struct Seen {
    sim: bool,
    opening: Option<Value>,
    link: Option<Value>,
    row: Option<Value>,
    rows: u64,
}

impl Seen {
    /// Of a recording that starts now, from a simulated car or a real one.
    pub fn starting(sim: bool) -> Seen {
        Seen {
            sim,
            ..Seen::default()
        }
    }

    pub fn take(&mut self, event: &Value) {
        match event["kind"].as_str() {
            Some("recording") => self.opening = Some(event.clone()),
            Some("connected" | "no_connection") => self.link = Some(event.clone()),
            Some("row") => {
                self.rows += 1;
                self.row = Some(event.clone());
            }
            _ => {}
        }
    }

    pub fn json(&self) -> Value {
        json!({
            "sim": self.sim,
            "opening": self.opening,
            "link": self.link,
            "row": self.row,
            "rows": self.rows,
        })
    }
}

/// Records to a CSV in `out` until `stop` is set, at `hz` rows a second at most;
/// with `dense` only the key values are read on every row. Progress goes to `emit`;
/// the returned value is the last event: `finished`, `nothing` or `failed`.
pub fn record(
    request: &Request,
    out: &Path,
    (hz, dense): (f64, bool),
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
) -> Value {
    set_lang(detect_lang(Some(&request.lang)));
    let options = match options(request) {
        Ok(options) => options,
        Err(message) => return json!({ "kind": "failed", "message": message }),
    };
    let mut plan = Plan::new(output_path(out, "drive", options.sim, "csv"), hz, None);
    plan.status_every = Duration::from_secs(1);
    plan.dense = dense;
    // the screen shows the values as they come
    plan.rows = true;
    driven(&options, &plan, stop, emit)
}

/// Reads the engine's values until `stop` is set, at `hz` rows a second at most, and
/// keeps no file. The values and every row go to `emit`; the returned value is the
/// last event, as for a recording.
pub fn watch(request: &Request, hz: f64, stop: &AtomicBool, emit: &mut dyn FnMut(Value)) -> Value {
    set_lang(detect_lang(Some(&request.lang)));
    match options(request) {
        Ok(options) => driven(&options, &Plan::watch(hz), stop, emit),
        Err(message) => json!({ "kind": "failed", "message": message }),
    }
}

// Runs the plan and says how it ended.
fn driven(
    options: &sonda_core::session::Options,
    plan: &Plan,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Value),
) -> Value {
    match drive::run(options, plan, stop, &mut |event| emit(event_json(event))) {
        Ok(Some(done)) => json!({
            "kind": "finished",
            "rows": done.rows,
            "connections": done.connections,
            "path": done.path,
        }),
        Ok(None) => json!({ "kind": "nothing" }),
        Err(error) => json!({ "kind": "failed", "message": error.to_string() }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;

    use crate::testing::Out;

    #[test]
    fn watching_names_the_values_then_sends_rows_and_saves_nothing() {
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        // a reading that sends no rows must fail the test, not hang it
        let late = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(5));
            late.store(true, Ordering::SeqCst);
        });
        let mut kinds = Vec::new();
        let mut emit = |event: Value| {
            let kind = event["kind"].as_str().unwrap().to_string();
            if kind == "watching" {
                assert!(event["values"].as_array().is_some_and(|v| !v.is_empty()));
            }
            if kind == "row" && kinds.iter().filter(|k| *k == "row").count() == 2 {
                stop.store(true, Ordering::SeqCst);
            }
            kinds.push(kind);
        };
        let last = watch(&sim(false, "en"), 50.0, &stop, &mut emit);
        assert_eq!(kinds[..2], ["watching", "connected"]);
        assert_eq!(kinds[2..], ["row", "row", "row"]);
        assert_eq!(last["kind"], "finished");
        assert!(last["path"].is_null());
    }

    #[test]
    fn a_read_tells_the_window_whether_the_engine_answered() {
        let out = Out::new("silent");
        let request = sim(false, "en");
        let faults = read_faults(&request, &out.0, &mut |_| true).unwrap();
        let versions = read_versions(&request, true, &out.0, &mut |_| true).unwrap();
        assert_eq!(faults["engineSilent"], false);
        assert_eq!(versions["engineSilent"], false);
    }

    fn all_faults(report: &Value) -> Vec<Value> {
        let modules = report["modules"].as_array().unwrap();
        let faults = modules.iter().flat_map(|m| m["faults"].as_array().unwrap());
        faults.cloned().collect()
    }

    fn unmarked(reply: &Value) -> bool {
        let faults = all_faults(&reply["report"]);
        faults.iter().all(|fault| fault.get("new").is_none())
    }

    fn put(path: impl AsRef<Path>, report: &Value) {
        std::fs::write(path, report.to_string()).unwrap();
    }

    #[test]
    fn a_fault_is_new_only_against_an_earlier_report_of_the_same_car() {
        let out = Out::new("history");
        let first = read_faults(&sim(false, "en"), &out.0, &mut |_| true).unwrap();
        assert_eq!(all_faults(&first["report"]).len(), 3);
        assert!(unmarked(&first));
        // pretend the earlier read lacked one fault, and that another car was read later
        let path = PathBuf::from(first["saved"][0].as_str().unwrap());
        let text = std::fs::read_to_string(&path).unwrap();
        let mut old: Value = serde_json::from_str(&text).unwrap();
        let modules = old["modules"].as_array_mut().unwrap();
        let with_fault = modules.iter_mut().find(|m| m["faults"][0].is_object());
        let gone = with_fault.unwrap()["faults"]
            .as_array_mut()
            .unwrap()
            .remove(0);
        put(&path, &old);
        let mut other = old.clone();
        other["vin"] = json!("ANOTHERCAR");
        other["modules"] = json!([]);
        put(out.0.join("faults_SIM_99991231_235959.json"), &other);
        // the same chassis number from a real car is not this simulated one
        let mut real = other.clone();
        real["vin"] = old["vin"].clone();
        real["simulation"] = json!(false);
        put(out.0.join("faults_99991231_235958.json"), &real);
        let second = read_faults(&sim(false, "en"), &out.0, &mut |_| true).unwrap();
        // with the chassis number hidden the car cannot be told apart, so nothing is marked
        let mut earlier = old.clone();
        let shown: String = old["vin"].as_str().unwrap().chars().take(10).collect();
        earlier["vin"] = json!(format!("{shown}•••••••"));
        put(out.0.join("faults_SIM_20000101_000000.json"), &earlier);
        let masked = read_faults(&sim(true, "en"), &out.0, &mut |_| true).unwrap();
        assert_eq!(masked["report"]["vin"], earlier["vin"]);
        assert!(unmarked(&masked));
        let marked = all_faults(&second["report"]);
        let new: Vec<&Value> = marked.iter().filter(|f| f["new"] == true).collect();
        assert_eq!(new.len(), 1);
        assert_eq!(new[0]["code"], gone["code"]);
        assert_eq!(marked.iter().filter(|f| f["new"] == false).count(), 2);
        // a module the earlier read could not read says nothing about its faults
        let mut unread = old.clone();
        for module in unread["modules"].as_array_mut().unwrap() {
            module["note"] = json!("no response");
        }
        put(&path, &unread);
        let third = read_faults(&sim(false, "en"), &out.0, &mut |_| true).unwrap();
        assert!(unmarked(&third));
        // a newer report that hides the number could be this car, so nothing is marked
        let mut hidden = old.clone();
        hidden["vin"] = masked["report"]["vin"].clone();
        put(out.0.join("faults_SIM_99991231_235957.json"), &hidden);
        put(&path, &old);
        let fourth = read_faults(&sim(false, "en"), &out.0, &mut |_| true).unwrap();
        assert!(unmarked(&fourth));
    }

    #[test]
    fn software_is_marked_changed_only_against_an_earlier_read_of_the_same_car() {
        let out = Out::new("changed");
        let read = || read_versions(&sim(false, "en"), true, &out.0, &mut |_| true).unwrap();
        let first = read();
        let modules = |reply: &Value| reply["report"]["modules"].as_array().unwrap().clone();
        assert!(modules(&first).iter().all(|m| m.get("changed").is_none()));
        // pretend the earlier read saw another date on one module and could not read another
        let path = PathBuf::from(first["saved"][0].as_str().unwrap());
        let mut old: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let dated = |m: &Value| m["date"].is_string() && m["note"].is_null();
        let list = old["modules"].as_array_mut().unwrap();
        let at = list.iter().position(dated).unwrap();
        let address = list[at]["address"].clone();
        list[at]["date"] = json!("2001-02-03");
        let unread = list
            .iter()
            .position(|m| dated(m) && m["address"] != address)
            .unwrap();
        let skipped = list[unread]["address"].clone();
        list[unread]["note"] = json!("no response");
        list[unread]["calid"] = json!(null);
        list[unread]["cvn"] = json!(null);
        put(&path, &old);
        let second = modules(&read());
        let of = |address: &Value| second.iter().find(|m| &m["address"] == address).unwrap();
        assert_eq!(of(&address)["changed"], true);
        assert_eq!(of(&address)["date_before"], "2001-02-03");
        assert!(of(&skipped).get("changed").is_none());
        let rest = second
            .iter()
            .filter(|m| m["address"] != address && m["address"] != skipped);
        let rest: Vec<&Value> = rest.filter(|m| m["note"].is_null()).collect();
        assert!(
            !rest.is_empty() && rest.iter().all(|m| m["changed"] == false),
            "{rest:?}"
        );
        assert!(rest.iter().all(|m| m.get("date_before").is_none()));
        // the saved file itself carries no marks
        let saved = std::fs::read_to_string(second_path(&out.0)).unwrap();
        assert!(!saved.contains("date_before") && !saved.contains("\"changed\""));
        // a fault report of the same car says nothing about software
        for name in std::fs::read_dir(&out.0).unwrap() {
            std::fs::remove_file(name.unwrap().path()).unwrap();
        }
        read_faults(&sim(false, "en"), &out.0, &mut |_| true).unwrap();
        assert!(modules(&read()).iter().all(|m| m.get("changed").is_none()));
    }

    // The newest saved software report in `out`.
    fn second_path(out: &Path) -> PathBuf {
        let mut names: Vec<PathBuf> = std::fs::read_dir(out)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.to_string_lossy().contains("versions_"))
            .collect();
        names.sort();
        names.pop().unwrap()
    }

    fn sim(hide_vin: bool, lang: &str) -> Request {
        Request {
            sim: true,
            hide_vin,
            lang: lang.into(),
            ip: None,
            adapter: None,
        }
    }

    #[test]
    fn a_check_through_an_adapter_says_which_step_failed() {
        let missing = if cfg!(windows) {
            "COM250"
        } else {
            "/dev/sonda-no-such-adapter"
        };
        let mut request = sim(false, "en");
        request.adapter = Some(format!(" {missing} "));
        // the simulated car needs no adapter: it is not even looked for
        assert!(options(&request).unwrap().adapter.is_none());
        assert!(check(&request).unwrap()["adapterFailed"].is_null());
        assert_eq!(serial_devices(true), json!([]));
        request.sim = false;
        assert_eq!(options(&request).unwrap().adapter.as_deref(), Some(missing));
        let failed = check(&request).unwrap();
        assert_eq!(failed["adapterFailed"]["step"], "device");
        // the words are the system's own, and the reason is told where it can be
        let said = failed["adapterFailed"]["text"].as_str().unwrap();
        assert!(!said.is_empty() && !said.contains("cannot open"), "{said}");
        let reason = if cfg!(unix) { "missing" } else { "other" };
        assert_eq!(failed["adapterFailed"]["reason"], reason);
        // no device named is a failure of the first step, never a try of the cable
        request.adapter = Some("  ".into());
        assert_eq!(options(&request).unwrap().adapter.as_deref(), Some(""));
        let unnamed = check(&request).unwrap();
        assert_eq!(unnamed["adapterFailed"]["step"], "device");
        assert_eq!(unnamed["adapterFailed"]["reason"], Value::Null);
        assert!(unnamed["adapterFailed"]["text"]
            .as_str()
            .unwrap()
            .contains("not a serial device"));
    }

    // Takes the words out of a read, as if they were in a language no one knows.
    fn unworded(mut data: Value) -> Value {
        for module in list_mut(&mut data, "/report/incomplete/silent") {
            module["name"] = json!("?");
        }
        for module in list_mut(&mut data, "/report/modules") {
            module["name"] = json!("?");
            for fault in list_mut(module, "/faults") {
                fault["status_text"] = json!(["?"]);
            }
        }
        for comparison in list_mut(&mut data, "/compared") {
            for module in list_mut(comparison, "/modules") {
                module["name"] = json!("?");
            }
        }
        for list in ["/signals", "/missing"] {
            for value in list_mut(&mut data, list) {
                value["label"] = json!("?");
            }
        }
        data
    }

    // The language is one setting for the whole process and the tests run side by
    // side in English, so the words are put back in English here.
    #[test]
    fn a_read_is_worded_again_from_its_numbers_without_the_car() {
        let out = Out::new("reword");
        let request = sim(false, "en");
        let reads = [
            read_faults(&request, &out.0, &mut |_| true).unwrap(),
            read_versions(&request, true, &out.0, &mut |_| true).unwrap(),
            read_pids(&request, Ok(&out.0)).unwrap(),
            // the second software read holds a comparison with the first
            read_versions(&request, true, &out.0, &mut |_| true).unwrap(),
        ];
        assert_eq!(reads[3]["compared"][0]["counts"]["changed"], Value::Null);
        // what differs is saved beside the second read, and the first has nothing to say
        let changes = |read: &Value| {
            let saved = read["saved"].as_array().unwrap().iter();
            saved
                .filter(|path| path.as_str().unwrap().contains(CHANGES_FILE))
                .count()
        };
        assert_eq!((changes(&reads[1]), changes(&reads[3])), (0, 1));
        assert!(reads[3]["compared"][0]["counts"]["same"].as_u64() > Some(0));
        for read in reads {
            let blank = unworded(read.clone());
            assert_ne!(blank, read);
            assert_eq!(reword("en", blank), read);
        }
        // what is not a read comes back as it was
        let other = json!({ "engine": null, "report": { "modules": [{ "address": "x" }] } });
        assert_eq!(reword("en", other.clone()), other);
    }

    #[test]
    fn check_reports_the_simulated_car_and_honours_hide_vin() {
        let open = check(&sim(false, "en")).unwrap();
        assert_eq!(open["vinEngine"], "SIMULATEDCAR00001");
        assert_eq!(open["engineAnswers"], true);
        assert_eq!(open["vinMismatch"], false);
        let hidden = check(&sim(true, "en")).unwrap();
        assert_eq!(hidden["vinGateway"], "SIMULATEDC•••••••");
        assert_eq!(hidden["vinEngine"], "SIMULATEDC•••••••");
    }

    #[test]
    fn versions_carry_a_verdict_and_are_saved() {
        let out = Out::new("versions");
        let reply = read_versions(&sim(false, "en"), false, &out.0, &mut |_| true).unwrap();
        assert_eq!(reply["verdict"]["kind"], "gearbox_before_engine");
        assert_eq!(reply["verdict"]["gearbox"], "2022-11-05");
        assert_eq!(reply["report"]["modules"].as_array().unwrap().len(), 2);
        let saved = std::fs::read_to_string(reply["saved"][0].as_str().unwrap()).unwrap();
        let on_disk: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(on_disk, reply["report"]);
        // the same read as a table: a heading and a row for each software unit
        let table = std::fs::read_to_string(reply["saved"][1].as_str().unwrap()).unwrap();
        assert!(table.contains("time,vin,module_address,"), "{table}");
        assert!(table.contains(",2022-11-05,"), "{table}");
        let mut steps = Vec::new();
        let mut note = |step| {
            steps.push(step);
            true
        };
        let all = read_versions(&sim(false, "en"), true, &out.0, &mut note).unwrap();
        assert_eq!(
            steps[0],
            json!({ "phase": "scan", "done": 1, "total": 239, "found": 0 })
        );
        assert_eq!(
            steps.last().unwrap(),
            &json!({
                "phase": "read",
                "module": 6,
                "done": 6,
                "total": 6,
                "name": "KOMBI (instrument cluster)",
                "address": 0x60,
            })
        );
        assert!(steps.contains(&json!({ "phase": "scan_done" })));
        assert_eq!(all["report"]["modules"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn faults_are_saved_with_the_vin_hidden_when_asked() {
        let out = Out::new("faults");
        let mut steps = Vec::new();
        let mut note = |step| {
            steps.push(step);
            true
        };
        let reply = read_faults(&sim(true, "en"), &out.0, &mut note).unwrap();
        let reads: Vec<&Value> = steps.iter().filter(|s| s["phase"] == "read").collect();
        // one step before each module and one after it
        assert_eq!(reads.len(), 12);
        assert_eq!(reads[4]["module"], 3);
        assert_eq!(reads[4]["done"], 2);
        assert_eq!(reads[5]["done"], 3);
        assert_eq!(reads[4]["total"], 6);
        assert_eq!(reply["report"]["total_faults"], 3);
        // the report says what a code means where the table knows it for the module
        let modules = reply["report"]["modules"].as_array().unwrap();
        let engine = modules.iter().find(|m| m["address"] == 0x12).unwrap();
        assert_eq!(engine["faults"][0]["code"], "255C00");
        assert!(engine["faults"][0]["meaning"]["text"].is_string());
        let kinds: Vec<&str> = reply["saved"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|path| path.as_str()?.rsplit('.').next())
            .collect();
        assert_eq!(kinds, ["json", "txt", "csv"]);
        for path in reply["saved"].as_array().unwrap() {
            let content = std::fs::read_to_string(path.as_str().unwrap()).unwrap();
            assert!(content.contains("SIMULATEDC•••••••"), "{path}");
            assert!(!content.contains("SIMULATEDCAR00001"), "{path}");
        }
    }

    #[test]
    fn a_recording_can_be_listed_and_analysed() {
        let out = Out::new("analysis");
        let stop = AtomicBool::new(false);
        let started = std::time::Instant::now();
        let mut emit = |_: Value| {
            if started.elapsed() > std::time::Duration::from_millis(300) {
                stop.store(true, Ordering::Relaxed);
            }
        };
        let last = record(&sim(false, "en"), &out.0, (50.0, false), &stop, &mut emit);
        assert_eq!(last["kind"], "finished");
        std::fs::write(out.0.join("notes.csv"), "x").unwrap();
        std::fs::write(out.0.join("drive_20200101_000000.csv"), "time,t_s\nx,0\n").unwrap();

        let listed = recordings::list(&out.0, &mut recordings::Cache::default());
        let names = listed["recordings"].as_array().unwrap();
        assert_eq!(names.len(), 2);
        assert_eq!(names[1]["name"], "drive_20200101_000000.csv");
        let newest = names[0]["name"].as_str().unwrap();
        let report = analyse_recording("en", false, &out.0, newest, None).unwrap();
        let ids: Vec<&str> = report["traces"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["id"].as_str())
            .collect();
        assert!(ids.contains(&"boost") && ids.contains(&"rpm"), "{ids:?}");
    }

    #[test]
    fn a_recording_tells_its_vin_and_hides_it_when_asked() {
        let out = Out::new("noted");
        std::fs::create_dir_all(&out.0).unwrap();
        let name = "drive_20200101_000000.csv";
        let body = "time,t_s,rpm\nx,0.0,800\nx,0.2,900\n";
        std::fs::write(out.0.join(name), format!("# vin=TESTCAR0000000001\n{body}")).unwrap();
        let open = analyse_recording("en", false, &out.0, name, None).unwrap();
        assert_eq!(open["vin"], "TESTCAR0000000001");
        assert_eq!(open["rows"], 2);
        let hidden = analyse_recording("en", true, &out.0, name, None).unwrap();
        assert_eq!(hidden["vin"], format!("TESTCAR000{}", "\u{2022}".repeat(7)));
        // a recording from before the note has none, hidden or not
        std::fs::write(out.0.join(name), body).unwrap();
        let old = analyse_recording("en", true, &out.0, name, None).unwrap();
        assert_eq!(old["vin"], Value::Null);
    }

    #[test]
    fn power_is_estimated_only_when_the_car_is_described() {
        let out = Out::new("power");
        // five seconds in one gear from 72 km/h, gaining 2 m/s2
        let row = |i: u32| {
            let kmh = 72.0 + 7.2 * f64::from(i) / 10.0;
            format!("{:.1},{:.1},{kmh:.0}\n", f64::from(i) / 10.0, kmh / 0.04)
        };
        let rows: String = (0..=50).map(row).collect();
        let name = "drive_20200101_000000.csv";
        std::fs::create_dir_all(&out.0).unwrap();
        std::fs::write(out.0.join(name), format!("t_s,rpm,speed_kmh\n{rows}")).unwrap();
        let car = Car::new(Some(1700.0), Some(140.0));
        let with = analyse_recording("en", false, &out.0, name, car).unwrap();
        assert!(
            with["power"]["best_kw"].as_f64().unwrap() > 80.0,
            "{}",
            with["power"]
        );
        assert_eq!(with["power"]["trace"]["id"], "wheel_power");
        let without = analyse_recording("en", false, &out.0, name, None).unwrap();
        assert!(without["power"].is_null());
        assert_eq!(
            (&with["car_known"], &without["car_known"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(without["rows"], 51);
    }

    #[test]
    fn only_recordings_in_the_output_folder_can_be_analysed() {
        let out = Out::new("names");
        std::fs::create_dir_all(out.0.join("inner")).unwrap();
        std::fs::write(out.0.join("secret.csv"), "time,t_s\nx,0\n").unwrap();
        for name in [
            "secret.csv",
            "../drive_x.csv",
            "inner/drive_x.csv",
            "drive_/../secret.csv",
        ] {
            let refused = analyse_recording("en", false, &out.0.join("inner"), name, None);
            assert_eq!(refused.unwrap_err(), "not a recording", "{name}");
        }
    }

    #[test]
    fn a_car_that_was_reached_but_not_read_says_where_it_is() {
        let (_, session) = connect(&sim(false, "en")).unwrap();
        let reply = reached_json(&session, "the read broke");
        assert_eq!(reply["link"], "simulation");
        assert_eq!(reply["address"], "simulation");
        assert_eq!(reply["failed"], "the read broke");
        assert!(reply.get("engineAnswers").is_none());
    }

    #[test]
    fn the_simulated_car_needs_no_adapter() {
        assert_eq!(adapters(true), json!([]));
        for adapter in adapters(false).as_array().unwrap() {
            assert!(adapter["ip"].as_str().unwrap().starts_with("169.254."));
        }
    }

    #[test]
    fn a_failed_save_still_returns_what_was_read() {
        let out = Out::new("blocked");
        std::fs::create_dir_all(&out.0).unwrap();
        let not_a_folder = out.0.join("file");
        std::fs::write(&not_a_folder, "x").unwrap();
        let reply = read_faults(&sim(false, "en"), &not_a_folder, &mut |_| true).unwrap();
        assert_eq!(reply["report"]["total_faults"], 3);
        assert_eq!(reply["saved"].as_array().unwrap().len(), 0);
        assert!(reply["saveError"].as_str().unwrap().contains("file"));
        let ok = read_versions(&sim(false, "en"), false, &out.0, &mut |_| true).unwrap();
        assert!(ok["saveError"].is_null());
    }

    #[test]
    fn pids_come_back_as_found_and_missing_lists() {
        let out = Out::new("pids");
        let pids = read_pids(&sim(false, "en"), Ok(&out.0)).unwrap();
        assert_eq!(pids["engine"], "12");
        // the table is saved beside the reports, one row per value under a heading
        let saved = pids["saved"][0].as_str().unwrap();
        assert!(
            saved.ends_with(".csv") && saved.contains("values_SIM_"),
            "{saved}"
        );
        let table = std::fs::read_to_string(saved).unwrap();
        assert!(table.contains("time,pid,label,") && table.contains(",rpm,"));
        assert_eq!(pids["saveError"], Value::Null);
        // without a folder the values are still read, and the reason is told
        let shown = read_pids(&sim(false, "en"), Err("no folder")).unwrap();
        assert_eq!(shown["signals"], pids["signals"]);
        assert_eq!(shown["saveError"], "no folder");
        assert_eq!(shown["saved"], json!([]));
        let signals = pids["signals"].as_array().unwrap();
        assert!(signals
            .iter()
            .any(|s| s["pid"] == "0C" && s["values"][0]["column"] == "rpm"));
        assert!(pids["missing"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["pid"] == "62"));
    }

    #[test]
    fn what_could_not_be_saved_is_kept_and_saved_on_another_try() {
        let out = Out::new("again");
        let shown = read_pids(&sim(false, "en"), Err("no folder")).unwrap();
        // what was not saved is kept, and saved once there is a folder
        let left = &shown["unsaved"];
        let table = left[0]["content"].as_str().unwrap();
        assert!(table.contains("time,pid,label,"));
        let again = save_again("en", Ok(&out.0), left).unwrap();
        assert_eq!(again["saveError"], Value::Null);
        assert_eq!(again["unsaved"], json!([]));
        let kept = std::fs::read_to_string(again["saved"][0].as_str().unwrap()).unwrap();
        assert_eq!(kept, table);
        // a name that could leave the folder is refused, and so is nothing at all
        let outside = json!([{ "name": "../sonda-test-outside.csv", "content": "x" }]);
        assert!(save_again("en", Ok(&out.0), &outside).is_err());
        assert!(save_again("en", Ok(&out.0), &json!([])).is_err());
        assert!(!out
            .0
            .parent()
            .unwrap()
            .join("sonda-test-outside.csv")
            .exists());
        // the saved file can be found by its name, and nothing outside the folder can
        let name = recordings::file_name(Path::new(again["saved"][0].as_str().unwrap()));
        assert!(recordings::saved_file("en", &out.0, &name).is_ok());
        assert!(recordings::saved_file("en", &out.0, "../sonda-test-outside.csv").is_err());
        assert!(recordings::saved_file("en", &out.0, "missing.csv").is_err());
    }

    use sonda_core::record::table_of;

    // How many rows of a short simulated recording hold engine load, and how many rows.
    fn load_cells(dense: bool, name: &str) -> (usize, usize) {
        let out = Out::new(name);
        let stop = AtomicBool::new(false);
        let mut seen = 0;
        let mut emit = |event: Value| {
            seen += usize::from(event["kind"] == "status");
            stop.store(seen >= 1, Ordering::Relaxed);
        };
        let last = record(&sim(false, "en"), &out.0, (50.0, dense), &stop, &mut emit);
        let whole = std::fs::read_to_string(last["path"].as_str().unwrap()).unwrap();
        let text = table_of(&whole);
        let at = text
            .lines()
            .next()
            .unwrap()
            .split(',')
            .position(|c| c == "load_pct");
        let cell = |line: &str| !line.split(',').nth(at.unwrap()).unwrap().is_empty();
        let rows = text.lines().skip(1).count();
        (text.lines().skip(1).filter(|line| cell(line)).count(), rows)
    }

    #[test]
    fn a_dense_recording_is_asked_for_by_the_window() {
        let (plain, rows) = load_cells(false, "plain-rows");
        assert!(rows >= 20 && plain == rows, "{plain} of {rows}");
        let (dense, rows) = load_cells(true, "dense-rows");
        assert!(
            rows >= 20 && dense >= 1 && dense <= rows / 10 + 1,
            "{dense} of {rows}"
        );
    }

    #[test]
    fn the_file_being_written_is_named_by_the_event_that_opens_it() {
        let open = json!({ "kind": "recording", "path": "/a/b/drive_20200101_000000.csv" });
        assert_eq!(
            recording_name(&open).as_deref(),
            Some("drive_20200101_000000.csv")
        );
        let done = json!({ "kind": "finished", "path": "/a/b/drive_20200101_000000.csv" });
        assert_eq!(recording_name(&done), None);
        assert_eq!(
            recording_name(&json!({ "kind": "recording", "path": "/a/notes.txt" })),
            None
        );
        assert_eq!(recording_name(&json!({ "kind": "recording" })), None);
    }

    #[test]
    fn the_pulls_with_a_drop_are_counted_only_where_one_was_checked() {
        let pull = |state: &str| json!({ "drop": { "state": state } });
        assert_eq!(
            drops_found(&[pull("drop"), pull("steady"), pull("drop")]),
            Some(2)
        );
        assert_eq!(drops_found(&[pull("steady"), pull("unchecked")]), Some(0));
        assert_eq!(drops_found(&[pull("unchecked"), pull("unchecked")]), None);
        assert_eq!(drops_found(&[]), None);
    }

    #[test]
    fn a_window_loaded_anew_is_told_what_the_recording_has_said() {
        let mut kept = Seen::starting(true);
        let fresh = json!({ "sim": true, "opening": null, "link": null, "row": null, "rows": 0 });
        assert_eq!(kept.json(), fresh);
        assert_eq!(Seen::starting(false).json()["sim"], false);
        let open = json!({ "kind": "recording", "path": "/a/drive.csv", "tiles": [] });
        let events = [
            open.clone(),
            json!({ "kind": "connected", "link": "ENET" }),
            json!({ "kind": "row", "t": 0.2, "values": [1] }),
            json!({ "kind": "status", "rows": 7 }),
            json!({ "kind": "row", "t": 0.4, "values": [2] }),
        ];
        events.iter().for_each(|event| kept.take(event));
        let told = kept.json();
        assert_eq!(told["opening"], open);
        assert_eq!(told["link"]["kind"], "connected");
        // the newest row, and the rows counted and not read from a status
        assert_eq!(told["row"]["t"], 0.4);
        assert_eq!(told["rows"], 2);
        kept.take(&json!({ "kind": "no_connection", "message": "x" }));
        assert_eq!(kept.json()["link"]["kind"], "no_connection");
    }

    #[test]
    fn a_recording_tells_the_screen_its_tiles_and_sends_every_row() {
        let out = Out::new("record-rows");
        let stop = AtomicBool::new(false);
        let mut seen: Vec<Value> = Vec::new();
        let mut emit = |event: Value| {
            // the first row ends it; a status without one before it would mean none come
            if event["kind"] == "row" || event["kind"] == "status" {
                stop.store(true, Ordering::Relaxed);
            }
            seen.push(event);
        };
        record(&sim(false, "en"), &out.0, (50.0, false), &stop, &mut emit);
        let of = |kind: &str| seen.iter().find(|event| event["kind"] == kind).unwrap();
        let open = of("recording");
        let columns = open["columns"].as_array().unwrap();
        assert_eq!(open["tiles"][0]["id"], "rpm");
        let rpm = open["tiles"][0]["actual"].as_u64().unwrap() as usize;
        assert_eq!(columns[rpm], "rpm");
        assert!(open["given"]
            .as_array()
            .unwrap()
            .contains(&json!("engine speed")));
        assert!(open["absent"].is_array());
        let row = of("row");
        assert_eq!(row["values"].as_array().unwrap().len(), columns.len());
        assert!(row["values"][rpm].is_number());
    }

    #[test]
    fn recording_reports_progress_and_stops_on_request() {
        let out = Out::new("record");
        let stop = AtomicBool::new(false);
        let mut kinds = Vec::new();
        let mut emit = |event: Value| {
            kinds.push(event["kind"].as_str().unwrap().to_string());
            if event["kind"] == "connected" {
                stop.store(true, Ordering::Relaxed);
            }
        };
        let last = record(&sim(false, "en"), &out.0, (20.0, false), &stop, &mut emit);
        assert_eq!(kinds, ["recording", "connected"]);
        assert_eq!(last["kind"], "finished");
        assert!(std::path::Path::new(last["path"].as_str().unwrap()).exists());

        let stopped = AtomicBool::new(true);
        let nothing = record(
            &sim(false, "en"),
            &out.0,
            (20.0, false),
            &stopped,
            &mut |_| {},
        );
        assert_eq!(nothing["kind"], "nothing");
    }

    #[test]
    fn a_bad_ip_address_is_refused_before_connecting() {
        let request = Request {
            ip: Some("not-an-ip".into()),
            ..Request::default()
        };
        assert!(check(&request).unwrap_err().contains("not an IPv4 address"));
        let blank = Request {
            sim: true,
            ip: Some("  ".into()),
            ..Request::default()
        };
        assert!(check(&blank).is_ok());
    }
}
