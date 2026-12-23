//! Reading the fault memory of every module that answers.
//!
//! Read only (UDS 0x19). Nothing is cleared: the clearing services are blocked in
//! the transport layer.

use std::time::Duration;

use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::progress::{read_each, scan_reported, Progress};
use crate::session::{Options, Session};
use crate::transport::Car;
use crate::uds::{engine_silent, hex, module_name};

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
/// The status flag by which a module asks for its warning lamp.
const LAMP: u8 = 0x80;

/// Whether a fault with this status asks for the warning lamp.
fn lamp(status: u8) -> bool {
    status & LAMP != 0
}

/// What the flags of a status say, the lamp last: the screen sets that one apart.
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
            LAMP,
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

/// What comes before the first stored value in a reply to "stored conditions of
/// one fault": the service, the report type, the code, its status, the record
/// number and the count of values.
const RECORD_HEAD: usize = 8;
/// The values that lead a stored record on the car this was checked on: the
/// distance in km as three bytes, then a second value of four bytes.
const KM_ID: [u8; 2] = [0x17, 0x00];
const NEXT_ID: [u8; 2] = [0x17, 0x01];
/// All bits set means the module had no distance to store.
const NO_KM: u32 = 0x00FF_FFFF;

/// The distance on the clock, in km, when a fault was stored, from the reply to
/// "stored conditions of one fault". Only for a record laid out as on the one car
/// this was checked against, a 2019 G20 320d whose clock agreed; `None` for
/// anything else, so a guess is never shown as a reading.
///
/// `request` is what was asked, so an answer about another fault is not read. Only
/// record number 1 is read, the one seen on that car; what a module with several
/// records per fault sends was not seen, so the figure is named "first record".
pub fn stored_km(request: &[u8], reply: &[u8]) -> Option<u32> {
    // the distance, then the second value whole: identifier and its four bytes
    let values = reply.get(RECORD_HEAD..RECORD_HEAD + 11)?;
    let asked = request.get(2..5)? == &reply[2..5];
    let framed = reply.starts_with(&[0x59, 0x04]) && asked && reply[6] == 1 && reply[7] >= 2;
    if !framed || values[..2] != KM_ID || values[5..7] != NEXT_ID {
        return None;
    }
    let km = u32::from_be_bytes([0, values[2], values[3], values[4]]);
    (km != NO_KM).then_some(km)
}

fn raw(car: &mut Car, address: u8, request: &[u8]) -> Result<Value> {
    match car.request(address, request, Duration::from_secs(2)) {
        Ok(reply) if request[1] == 0x04 => Ok(json!({
            "raw": hex(&reply.data), "km": stored_km(request, &reply.data),
        })),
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
            "lamp": lamp(status),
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
    let addresses = scan_reported(car, &mut progress)?;
    read_each(&addresses, &mut progress, |address| {
        let module = read_module(car, address)?;
        let summary = match module.get("note").and_then(Value::as_str) {
            Some(note) => note.to_string(),
            None => format!(
                "{}: {}",
                tr("faults", "grešaka"),
                module["faults"].as_array().map_or(0, Vec::len)
            ),
        };
        Ok((module, summary))
    })
}

/// Writes into every fault what its code means, where Sonda's table knows it for the
/// module it was read from: a `meaning` with the words and the kind of module they are
/// said of. Where the table knows the code only for other kinds of module, the fault
/// gets those as `possible` and no meaning. Where its rows for a diesel and a petrol
/// engine differ, the fault says it `depends` on the engine and gets the engine rows
/// as `possible`, each with its `engine`. A fault the table does not know stays
/// without any of these, and so do all of them should the table not read.
pub fn describe(modules: &mut [Value]) {
    let codes_of = |module: &Value| {
        let faults = module["faults"].as_array().cloned().unwrap_or_default();
        faults
            .into_iter()
            .filter_map(|fault| fault["code"].as_str().map(str::to_string))
    };
    let mut codes: Vec<String> = modules.iter().flat_map(codes_of).collect();
    codes.sort();
    codes.dedup();
    let known = crate::codes::meanings(&codes).unwrap_or_default();
    for module in modules {
        let address = module["address"].as_u64().unwrap_or(0) as u8;
        let Some(faults) = module["faults"].as_array_mut() else {
            continue;
        };
        for fault in faults {
            let Some(rows) = fault["code"].as_str().and_then(|code| known.get(code)) else {
                continue;
            };
            let said = |row: &crate::codes::Meaning| {
                let engine = crate::codes::fuel(row);
                json!({ "text": row.text, "module": row.module, "engine": engine })
            };
            use crate::codes::{about, best, possible, Choice};
            match best(rows, address) {
                Choice::Row(row) => fault["meaning"] = said(row),
                Choice::Engine => {
                    fault["depends"] = json!("engine");
                    let engines = possible(about(rows, address));
                    fault["possible"] = engines.into_iter().map(said).collect();
                }
                Choice::Unknown => {
                    fault["possible"] = possible(rows).into_iter().map(said).collect();
                }
            }
        }
    }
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
    let mut modules = read_all(&mut session.car, progress)?;
    describe(&mut modules);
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
    if let Some(meaning) = fault["meaning"]["text"].as_str() {
        lines.push(format!("      {meaning}"));
    }
    for row in list(fault, "possible") {
        let maybe = tr("possibly", "moguće");
        lines.push(format!(
            "      {maybe}: {} ({})",
            text(&row, "text"),
            text(&row, "module")
        ));
    }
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
    if let Some(km) = fault["freeze_frame"]["km"].as_u64() {
        let first = tr("first stored record at", "prvi spremljeni zapis na");
        lines.push(format!("      {first} {km} km"));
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
            "- Codes are in BMW's hexadecimal form (for example 255C00). The line under a \
             code says what it means, in English, from Sonda's own table. It is a \
             guide: the same code can mean something else on another model. \"possibly\" \
             marks what the code means for another kind of module. A code without such a \
             line is not in the table.",
            "- Kodovi su u BMW-ovom heksadekadskom obliku (npr. 255C00). Redak ispod koda \
             kaže što znači, na engleskom, iz Sondine tablice. To je putokaz: \
             isti kod na drugom modelu može značiti nešto drugo. \"moguće\" označava što \
             kod znači za drugu vrstu modula. Kod bez takvog retka nije u tablici.",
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

    // service, type, code, status, record 1, three values, then the values
    const RECORD: [u8; 19] = [
        0x59, 0x04, 0xCD, 0x97, 0x63, 0x2F, 0x01, 0x03, 0x17, 0x00, 0x01, 0xE2, 0x40, 0x17, 0x01,
        0x00, 0x00, 0x00, 0x00,
    ];
    const ASKED: [u8; 6] = [0x19, 0x04, 0xCD, 0x97, 0x63, 0xFF];

    fn km(reply: &[u8]) -> Option<u32> {
        stored_km(&ASKED, reply)
    }

    fn changed(at: usize, byte: u8) -> Vec<u8> {
        let mut record = RECORD.to_vec();
        record[at] = byte;
        record
    }

    #[test]
    fn the_stored_distance_is_read_only_from_the_layout_that_was_checked() {
        assert_eq!(km(&RECORD), Some(123_456));
        // the second value must be there whole
        assert_eq!(km(&RECORD[..18]), None);
        assert_eq!(km(&[]), None);
        // an answer about another fault, or another record than the first
        assert_eq!(
            stored_km(&[0x19, 0x04, 0xCD, 0x97, 0x67, 0xFF], &RECORD),
            None
        );
        assert_eq!(stored_km(&[0x19, 0x04], &RECORD), None);
        assert_eq!(km(&changed(6, 2)), None);
        // another service, report type, leading value or following value: not this layout
        for (at, byte) in [
            (0, 0x7F),
            (1, 0x06),
            (8, 0x18),
            (9, 0x01),
            (13, 0x18),
            (14, 0x02),
        ] {
            assert_eq!(km(&changed(at, byte)), None, "byte {at}");
        }
        // a record of one value cannot hold the two that mark the layout
        assert_eq!(km(&changed(7, 1)), None);
        assert_eq!(km(&changed(7, 2)), Some(123_456));
        // all bits set is the module saying it had no distance
        let mut none = RECORD.to_vec();
        none[10..13].fill(0xFF);
        assert_eq!(km(&none), None);
        assert_eq!(km(&changed(12, 0x41)), Some(123_457));
    }

    #[test]
    fn a_fault_is_described_from_the_table_by_the_module_it_was_read_from() {
        let fault = |code: &str| json!({ "code": code, "status": "2F" });
        let mut modules = vec![
            json!({ "address": 0x29, "faults": [fault("480763"), fault("FFFFFE")] }),
            json!({ "address": 0x12, "note": "no answer" }),
            json!({ "address": 0x72, "faults": [fault("480763")] }),
        ];
        describe(&mut modules);
        let known = &modules[0]["faults"][0];
        assert_eq!(
            known["meaning"]["text"],
            "EPBi right - Electrical short circuit"
        );
        assert!(known["meaning"]["module"]
            .as_str()
            .unwrap()
            .starts_with("Brakes"));
        assert!(known.get("possible").is_none());
        assert!(modules[0]["faults"][1].get("meaning").is_none());
        assert!(modules[0]["faults"][1].get("possible").is_none());
        // read from the seat module the same code is not described, only offered
        let other = &modules[2]["faults"][0];
        assert!(other.get("meaning").is_none());
        let offered = other["possible"].as_array().unwrap();
        assert!(offered.len() >= 2);
        assert!(offered[0]["module"].as_str().unwrap().starts_with("Brakes"));
        let lines = fault_lines(other);
        assert!(lines[1].starts_with("      possibly: EPBi"), "{}", lines[1]);
        // the report says it under the code, and nothing for a code it does not know
        let said = fault_lines(known);
        assert_eq!(said[1], "      EPBi right - Electrical short circuit");
        assert_eq!(fault_lines(&modules[0]["faults"][1]).len(), said.len() - 1);
    }

    #[test]
    fn an_engine_fault_the_table_words_by_engine_says_that_it_depends() {
        // a code the table also has for the battery module
        let fault = json!({ "code": "030DA1", "status": "28" });
        let mut modules = vec![json!({ "address": 0x12, "faults": [fault] })];
        describe(&mut modules);
        let told = &modules[0]["faults"][0];
        assert!(told.get("meaning").is_none());
        assert_eq!(told["depends"], "engine");
        let engines: Vec<&str> = told["possible"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["engine"].as_str())
            .collect();
        assert!(engines.contains(&"diesel") && engines.contains(&"petrol"));
        // only the engine's rows are offered, not another module's
        assert_eq!(engines.len(), told["possible"].as_array().unwrap().len());
        // the brakes row of the earlier test has no engine and says nothing of one
        let other = json!({ "code": "480763", "status": "28" });
        let mut modules = vec![json!({ "address": 0x72, "faults": [other] })];
        describe(&mut modules);
        let told = &modules[0]["faults"][0];
        assert!(told.get("depends").is_none());
        assert!(told["possible"][0]["engine"].is_null());
    }

    #[test]
    fn the_text_report_names_the_stored_distance_when_there_is_one() {
        let fault = |frame: Value| {
            json!({ "code": "CD9763", "status": "2F", "freeze_frame": frame,
                    "extended_data": { "raw": "5906" } })
        };
        let with = fault_lines(&fault(json!({ "raw": "5904", "km": 123_456 })));
        assert!(
            with.iter()
                .any(|line| line.trim() == "first stored record at 123456 km"),
            "{with:?}"
        );
        for frame in [
            json!({ "raw": "5904", "km": null }),
            json!({ "unavailable": "x" }),
        ] {
            let without = fault_lines(&fault(frame));
            assert!(
                !without.iter().any(|line| line.contains("stored record at")),
                "{without:?}"
            );
        }
    }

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

    #[test]
    fn the_lamp_is_its_own_flag_and_the_last_one_said() {
        assert!(lamp(0xAF));
        assert!(!lamp(0x7F));
        let all = describe_status(0xFF);
        assert_eq!(all.last(), describe_status(LAMP).first());
        assert_eq!(describe_status(0x7F).len(), all.len() - 1);
    }
}
