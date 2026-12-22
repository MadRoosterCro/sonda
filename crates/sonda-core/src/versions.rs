//! Software versions and the date a module was last programmed (SVK, DID 0xF101).
//!
//! Read only (UDS 0x22 and OBD mode 09). Answers the question: when a workshop
//! "restored the car to factory software", did it program the gearbox too, or only
//! the engine?
//!
//! The SVK layout comes from public descriptions. On a 2019 G20 the answers had
//! exactly the expected length and gave plausible dates, but the dates were not
//! compared against ISTA. The raw answer is always kept.

use std::time::Duration;

use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::progress::Progress;
use crate::session::{Options, Session};
use crate::transport::{Car, ENGINE, GEARBOX};
use crate::uds::{engine_silent, hex, module_name, read_did, scan_modules_while};

const DID_SVK: u16 = 0xF101;
const HEADER: usize = 17;
const ENTRY: usize = 8; // class (1) + SGBM id (4) + version (3)

fn class_name(class: u8) -> String {
    match class {
        0x01 => "HWEL (hardware)".into(),
        0x02 => "HWAP".into(),
        0x03 => "HWFR".into(),
        0x04 => "GWTB".into(),
        0x05 => "CAFD (coding)".into(),
        0x06 => "BTLD (bootloader)".into(),
        0x07 => "FLSL".into(),
        0x08 => "SWFL (software)".into(),
        0x09 => "SWFF".into(),
        0x0A => "SWPF".into(),
        0x0B => "ONPS".into(),
        0x0C => "IBAD".into(),
        0x0D => "SWFK (software)".into(),
        0x0F => "FAFP".into(),
        other => format!("0x{other:02X}"),
    }
}

fn bcd(b: u8) -> Option<u8> {
    ((b >> 4) < 10 && (b & 0xF) < 10).then(|| (b >> 4) * 10 + (b & 0xF))
}

/// Interprets an SVK answer. `layout_confirmed` is true when the length matches the
/// entry count; only then are the units listed and the date trustworthy.
pub fn parse_svk(d: &[u8]) -> Value {
    let mut result = json!({ "raw": hex(d), "date": null, "units": [], "layout_confirmed": false });
    if d.len() < 7 {
        return result;
    }
    let count = u16::from_be_bytes([d[2], d[3]]) as usize;
    let confirmed = d.len() == HEADER + ENTRY * count;
    result["layout_confirmed"] = json!(confirmed);
    if let (Some(y), Some(m), Some(day)) = (bcd(d[4]), bcd(d[5]), bcd(d[6])) {
        if (1..=12).contains(&m) && (1..=31).contains(&day) {
            result["date"] = json!(format!("20{y:02}-{m:02}-{day:02}"));
        }
    }
    if confirmed {
        let units: Vec<Value> = d[HEADER..]
            .as_chunks::<ENTRY>()
            .0
            .iter()
            .map(|z| {
                json!({
                    "class": class_name(z[0]),
                    "id": hex(&z[1..5]).to_uppercase(),
                    "version": format!("{:03}.{:03}.{:03}", z[5], z[6], z[7]),
                })
            })
            .collect();
        result["units"] = json!(units);
    }
    result
}

/// OBD mode 09: calibration id (CALID, PID 04) and its verification number (CVN, PID 06).
///
/// The CVN is computed from the calibration content: if it differs from the factory
/// value for the same CALID, the software was changed. An identical CVN is not full
/// proof that it was not, because a tuner can set it.
pub fn read_calibration(car: &mut Car, address: u8) -> Result<Value> {
    let mut result = json!({ "calid": [], "cvn": [] });
    for (pid, key, step) in [(0x04u8, "calid", 16usize), (0x06, "cvn", 4)] {
        let d = match car.request(address, &[0x09, pid], Duration::from_secs(2)) {
            Ok(reply) => reply.data[2..].to_vec(),
            Err(Error::NoResponse(_)) | Err(Error::Negative { .. }) => continue,
            Err(e) => return Err(e),
        };
        result[format!("{key}_raw")] = json!(hex(&d));
        // the first byte is the number of entries
        let body = if d.len() % step == 1 { &d[1..] } else { &d[..] };
        let items: Vec<String> = body
            .chunks_exact(step)
            .map(|part| {
                if key == "calid" {
                    String::from_utf8_lossy(part)
                        .trim_end_matches(['\0', ' '])
                        .to_string()
                } else {
                    hex(part).to_uppercase()
                }
            })
            .collect();
        result[key] = json!(items);
    }
    Ok(result)
}

/// Reads software versions, programming date, CALID and CVN of one module.
pub fn read_module(car: &mut Car, address: u8) -> Result<Value> {
    let mut module = json!({ "address": address, "name": module_name(address) });
    let obj = module.as_object_mut().unwrap();
    if let Value::Object(cal) = read_calibration(car, address)? {
        obj.extend(cal);
    }
    match read_did(car, address, DID_SVK, Duration::from_secs(2)) {
        Ok(d) => {
            if let Value::Object(svk) = parse_svk(&d) {
                obj.extend(svk);
            }
        }
        Err(e @ Error::Negative { .. }) => {
            obj.insert("note".into(), json!(format!("refused: {e}")));
        }
        Err(Error::NoResponse(_)) => {
            obj.insert("note".into(), json!("no response"));
            obj.insert("silent".into(), json!(true));
        }
        Err(e) => return Err(e),
    }
    Ok(module)
}

/// What the two programming dates say about each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    GearboxBeforeEngine { engine: String, gearbox: String },
    SameDay(String),
    GearboxAfterEngine { engine: String, gearbox: String },
    Unknown,
}

/// Compares ISO dates (`YYYY-MM-DD`) of the engine and gearbox modules.
pub fn compare(engine: Option<&str>, gearbox: Option<&str>) -> Verdict {
    match (engine, gearbox) {
        (Some(e), Some(g)) if g < e => Verdict::GearboxBeforeEngine {
            engine: e.into(),
            gearbox: g.into(),
        },
        (Some(e), Some(g)) if g == e => Verdict::SameDay(e.into()),
        (Some(e), Some(g)) => Verdict::GearboxAfterEngine {
            engine: e.into(),
            gearbox: g.into(),
        },
        _ => Verdict::Unknown,
    }
}

fn date_of(modules: &[Value], address: u8) -> Option<&str> {
    modules.iter().find(|m| m["address"] == address)?["date"].as_str()
}

/// Compares the engine and gearbox dates found in a list of read modules.
pub fn verdict_of(modules: &[Value]) -> Verdict {
    compare(date_of(modules, ENGINE), date_of(modules, GEARBOX))
}

/// Reads engine and gearbox, or every module with `all`, and builds the report value.
pub fn collect(
    session: &mut Session,
    options: &Options,
    all: bool,
    mut progress: impl FnMut(Progress) -> bool,
) -> Result<Value> {
    let addresses = if all {
        let mut going = true;
        let found = scan_modules_while(&mut session.car, |address, found| {
            going = progress(Progress::Scan { address, found });
            going
        })?;
        if !going || !progress(Progress::ScanDone) {
            return Err(Error::Stopped);
        }
        found
    } else {
        vec![ENGINE, GEARBOX]
    };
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
        modules.push(read_module(&mut session.car, address)?);
        let step = Progress::Read {
            address,
            done: index + 1,
            total,
            summary: String::new(),
        };
        progress(step);
    }
    Ok(json!({
        "time": crate::clock::iso_seconds(),
        "vin": options.vin(session.vin.as_deref()),
        "simulation": options.sim,
        "engine_silent": engine_silent(&modules),
        "modules": modules,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svk(date: [u8; 3], entries: &[[u8; 8]]) -> Vec<u8> {
        let mut d = vec![
            0x01,
            0x00,
            0x00,
            entries.len() as u8,
            date[0],
            date[1],
            date[2],
        ];
        d.extend_from_slice(&[0; 10]);
        for e in entries {
            d.extend_from_slice(e);
        }
        d
    }

    #[test]
    fn parses_date_and_units() {
        let d = svk(
            [0x23, 0x04, 0x24],
            &[[0x08, 0x00, 0x00, 0x5F, 0x6F, 50, 93, 0]],
        );
        let r = parse_svk(&d);
        assert_eq!(r["date"], "2023-04-24");
        assert_eq!(r["layout_confirmed"], true);
        assert_eq!(r["units"][0]["id"], "00005F6F");
        assert_eq!(r["units"][0]["version"], "050.093.000");
        assert_eq!(r["units"][0]["class"], "SWFL (software)");
    }

    #[test]
    fn unexpected_length_is_flagged_and_units_are_not_guessed() {
        let mut d = svk([0x23, 0x04, 0x24], &[[0x08, 0, 0, 0, 1, 1, 2, 3]]);
        d.push(0xAA);
        let r = parse_svk(&d);
        assert_eq!(r["layout_confirmed"], false);
        assert!(r["units"].as_array().unwrap().is_empty());
        assert!(parse_svk(&[0x01, 0x02])["date"].is_null());
        assert!(parse_svk(&svk([0x23, 0x13, 0x24], &[]))["date"].is_null()); // month 13
    }

    #[test]
    fn compares_dates() {
        assert!(matches!(
            compare(Some("2026-02-24"), Some("2023-04-24")),
            Verdict::GearboxBeforeEngine { .. }
        ));
        assert_eq!(
            compare(Some("2026-02-24"), Some("2026-02-24")),
            Verdict::SameDay("2026-02-24".into())
        );
        assert!(matches!(
            compare(Some("2023-01-01"), Some("2024-01-01")),
            Verdict::GearboxAfterEngine { .. }
        ));
        assert_eq!(compare(None, Some("2024-01-01")), Verdict::Unknown);
    }
}
