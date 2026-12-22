//! Reading the fault memory of every module that answers.
//!
//! Read only (UDS 0x19). Nothing is cleared: the clearing services are blocked in
//! the transport layer.

use std::time::Duration;

use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::progress::Progress;
use crate::session::{Options, Session};
use crate::transport::Car;
use crate::uds::{engine_silent, hex, module_name, scan_modules_while};

/// All status bits except "test not completed" (0x10, 0x40), which are not faults.
const MASK: u8 = 0xAF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Active,
    Stored,
    Historic,
}

impl Kind {
    pub fn of(status: u8) -> Kind {
        if status & 0x01 != 0 {
            Kind::Active
        } else if status & 0x0C != 0 {
            Kind::Stored
        } else {
            Kind::Historic
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Kind::Active => "active",
            Kind::Stored => "stored",
            Kind::Historic => "historic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::Active => tr("ACTIVE", "AKTIVNA"),
            Kind::Stored => tr("STORED", "SPREMLJENA"),
            Kind::Historic => tr("HISTORIC", "POVIJESNA"),
        }
    }
}

/// Plain-language meaning of each set status bit.
pub fn describe_status(status: u8) -> Vec<&'static str> {
    [
        (
            0x01,
            tr(
                "test failing now (the fault is present NOW)",
                "test trenutno pada (greška je prisutna SADA)",
            ),
        ),
        (
            0x02,
            tr("failed in this driving cycle", "pala u ovom ciklusu vožnje"),
        ),
        (0x04, tr("pending", "na čekanju")),
        (0x08, tr("confirmed (stored)", "potvrđena (spremljena)")),
        (
            0x20,
            tr(
                "failed at least once since last clear",
                "pala barem jednom od zadnjeg brisanja",
            ),
        ),
        (
            0x80,
            tr("warning lamp requested", "pali lampicu upozorenja"),
        ),
    ]
    .into_iter()
    .filter(|(bit, _)| status & bit != 0)
    .map(|(_, text)| text)
    .collect()
}

/// `(code, status)` pairs from the answer to `19 02`.
pub fn parse_faults(reply: &[u8]) -> Vec<(u32, u8)> {
    reply
        .get(3..)
        .unwrap_or(&[])
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|c| c[..3].iter().any(|&b| b != 0))
        .map(|c| ((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32, c[3]))
        .collect()
}

fn raw(car: &mut Car, address: u8, request: &[u8]) -> Result<Value> {
    match car.request(address, request, Duration::from_secs(2)) {
        Ok(reply) => Ok(json!({ "raw": hex(&reply.data) })),
        Err(Error::NoResponse(_)) => Ok(json!({ "unavailable": "no response" })),
        Err(e @ Error::Negative { .. }) => Ok(json!({ "unavailable": e.to_string() })),
        Err(e) => Err(e),
    }
}

/// Reads the fault memory of one module.
pub fn read_module(car: &mut Car, address: u8) -> Result<Value> {
    let mut module = json!({ "address": address, "name": module_name(address), "faults": [] });
    let mut answer = None;
    for mask in [MASK, 0x0C] {
        match car.request(address, &[0x19, 0x02, mask], Duration::from_secs(3)) {
            Ok(reply) => {
                answer = Some(reply.data);
                module["mask"] = json!(mask);
                break;
            }
            Err(e @ Error::Negative { .. }) => {
                module["note"] = json!(format!("fault read refused: {e}"))
            }
            Err(Error::NoResponse(_)) => {
                module["note"] = json!("no response to the fault read");
                module["silent"] = json!(true);
                break;
            }
            Err(e) => return Err(e),
        }
    }
    let Some(answer) = answer else {
        return Ok(module);
    };
    module.as_object_mut().unwrap().remove("note");
    module["raw_reply"] = json!(hex(&answer));
    let mut faults = Vec::new();
    for (code, status) in parse_faults(&answer) {
        let c = [(code >> 16) as u8, (code >> 8) as u8, code as u8];
        faults.push(json!({
            "code": format!("{code:06X}"),
            "status": format!("{status:02X}"),
            "kind": Kind::of(status).id(),
            "status_text": describe_status(status),
            "freeze_frame": raw(car, address, &[0x19, 0x04, c[0], c[1], c[2], 0xFF])?,
            "extended_data": raw(car, address, &[0x19, 0x06, c[0], c[1], c[2], 0xFF])?,
        }));
    }
    module["faults"] = json!(faults);
    Ok(module)
}

/// Scans for modules and reads the fault memory of each one.
///
/// `progress` gets every step and returns whether to go on. When it says no before
/// a module is read, the read ends with [`Error::Stopped`] and nothing more is asked
/// of the car. What it answers to a finished module is not looked at.
pub fn read_all(car: &mut Car, mut progress: impl FnMut(Progress) -> bool) -> Result<Vec<Value>> {
    let mut going = true;
    let addresses = scan_modules_while(car, |address, found| {
        going = progress(Progress::Scan { address, found });
        going
    })?;
    if !going || !progress(Progress::ScanDone) {
        return Err(Error::Stopped);
    }
    let total = addresses.len();
    let mut modules = Vec::new();
    for (index, address) in addresses.into_iter().enumerate() {
        let next = Progress::Reading {
            address,
            index,
            total,
        };
        if !progress(next) {
            return Err(Error::Stopped);
        }
        let module = read_module(car, address)?;
        let summary = match module.get("note").and_then(Value::as_str) {
            Some(note) => note.to_string(),
            None => format!(
                "{}: {}",
                tr("faults", "grešaka"),
                module["faults"].as_array().map_or(0, Vec::len)
            ),
        };
        let step = Progress::Read {
            address,
            done: index + 1,
            total,
            summary,
        };
        modules.push(module);
        progress(step);
    }
    Ok(modules)
}

pub fn count(modules: &[Value]) -> usize {
    modules
        .iter()
        .map(|m| m["faults"].as_array().map_or(0, Vec::len))
        .sum()
}

/// Reads every module and builds the report value that front ends show and save.
pub fn collect(
    session: &mut Session,
    options: &Options,
    progress: impl FnMut(Progress) -> bool,
) -> Result<Value> {
    let modules = read_all(&mut session.car, progress)?;
    let vin = session.best_vin()?;
    Ok(json!({
        "time": crate::clock::iso_seconds(),
        "vin": options.vin(vin.as_deref()),
        "link": session.car.link_name(),
        "simulation": options.sim,
        "total_faults": count(&modules),
        "engine_silent": engine_silent(&modules),
        "modules": modules,
    }))
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn list(value: &Value, key: &str) -> Vec<Value> {
    value[key].as_array().cloned().unwrap_or_default()
}

fn header_lines(result: &Value, modules: &[Value]) -> Vec<String> {
    let sim = if result["simulation"].as_bool().unwrap_or(false) {
        tr(
            "   *** SIMULATION - MADE-UP DATA ***",
            "   *** SIMULACIJA - IZMIŠLJENI PODACI ***",
        )
    } else {
        ""
    };
    let title = tr("FAULT REPORT", "IZVJEŠTAJ O GREŠKAMA");
    let read_at = tr("Read at", "Vrijeme čitanja");
    let answering = tr("Modules answering", "Modula koji odgovaraju");
    let total = tr("faults in total", "ukupno grešaka");
    let vin = result["vin"].as_str().unwrap_or("-");
    vec![
        format!("{title}{sim}"),
        format!("{read_at}: {}", text(result, "time")),
        format!(
            "VIN: {vin}    {}: {}",
            tr("link", "veza"),
            text(result, "link")
        ),
        format!(
            "{answering}: {}    {total}: {}",
            modules.len(),
            count(modules)
        ),
        String::new(),
    ]
}

fn fault_lines(fault: &Value) -> Vec<String> {
    let status = u8::from_str_radix(text(fault, "status"), 16).unwrap_or(0);
    let mut lines = vec![format!(
        "   {}   [{}]   status 0x{status:02X}: {}",
        text(fault, "code"),
        Kind::of(status).label(),
        describe_status(status).join("; ")
    )];
    let extended = tr("extended data", "prošireni podaci");
    for (title, key) in [
        ("freeze frame", "freeze_frame"),
        (extended, "extended_data"),
    ] {
        let data = &fault[key];
        let value = match data.get("raw").and_then(Value::as_str) {
            Some(raw) => raw.to_string(),
            None => format!(
                "{} ({})",
                tr("unavailable", "nedostupno"),
                text(data, "unavailable")
            ),
        };
        lines.push(format!("      {title}: {value}"));
    }
    lines
}

fn module_lines(module: &Value) -> Vec<String> {
    let address = module["address"].as_u64().unwrap_or(0);
    let name = text(module, "name");
    let mut lines = vec![format!(
        "== {} 0x{address:02X}  {name} ==",
        tr("Module", "Modul")
    )];
    let faults = list(module, "faults");
    if let Some(note) = module.get("note").and_then(Value::as_str) {
        lines.push(format!("   ({note})"));
    } else if faults.is_empty() {
        lines.push(format!("   {}", tr("no faults", "nema grešaka")));
    }
    lines.extend(faults.iter().flat_map(fault_lines));
    lines.push(String::new());
    lines
}

fn notes() -> [&'static str; 5] {
    [
        tr("Notes:", "Napomene:"),
        tr(
            "- Codes are in BMW's hexadecimal form (for example 255C00). This tool does NOT \
             know what a code means: BMW's descriptions are not public. Look the code up in \
             ISTA or give it to a workshop.",
            "- Kodovi su u BMW-ovom heksadekadskom obliku (npr. 255C00). Ovaj alat NE zna \
             opis koda: BMW-ovi opisi nisu javni. Potraži kod u ISTA-i ili ga daj servisu.",
        ),
        tr(
            "- Freeze frames and extended data are stored RAW (hexadecimal). BMW does not \
             document their content; ISTA can interpret them.",
            "- Freeze-frame i prošireni podaci spremljeni su SIROVO (heksadekadski). Njihov \
             sadržaj BMW ne dokumentira javno; ISTA ih zna protumačiti.",
        ),
        tr(
            "- Module names are approximate.",
            "- Nazivi modula su orijentacijski.",
        ),
        tr(
            "- Nothing was cleared. This tool cannot clear faults.",
            "- Ništa nije obrisano. Ovaj alat ne može brisati greške.",
        ),
    ]
}

/// A readable text report of the value built by the `faults` command.
pub fn report(result: &Value) -> String {
    let modules = list(result, "modules");
    let mut lines = header_lines(result, &modules);
    if result["engine_silent"] == true {
        let warning = tr(
            "INCOMPLETE: the engine module did not answer. On G-series cars the engine, \
             gearbox and stability modules answer only with the engine running.",
            "NEPOTPUNO: računalo motora nije odgovorilo. Na G seriji računala motora, \
             mjenjača i stabilnosti odgovaraju samo dok motor radi.",
        );
        lines.extend([warning.to_string(), String::new()]);
    }
    lines.extend(modules.iter().flat_map(module_lines));
    lines.extend(notes().iter().map(|n| n.to_string()));
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_without_the_engine_says_it_is_incomplete() {
        let body = json!({ "address": 0x40, "name": "BDC", "faults": [] });
        let whole = json!({ "modules": [body], "engine_silent": false });
        let partial = json!({ "modules": [body], "engine_silent": true });
        assert!(!report(&whole).contains("INCOMPLETE"));
        assert!(report(&partial).contains("INCOMPLETE"));
    }

    #[test]
    fn parses_fault_list() {
        let reply = [
            0x59, 0x02, 0xFF, 0xCD, 0x97, 0x63, 0x2F, 0x27, 0x7E, 0x00, 0x21, 0, 0, 0, 0,
        ];
        assert_eq!(
            parse_faults(&reply),
            vec![(0xCD9763, 0x2F), (0x277E00, 0x21)]
        );
        assert!(parse_faults(&[0x59, 0x02, 0xFF]).is_empty());
    }

    #[test]
    fn classifies_status() {
        assert_eq!(Kind::of(0x2F), Kind::Active);
        assert_eq!(Kind::of(0x28), Kind::Stored);
        assert_eq!(Kind::of(0x20), Kind::Historic);
    }
}
