//! Helpers on top of [`Car::request`]: reading identifiers, OBD PIDs, and finding modules.

use std::time::Duration;

use serde_json::Value;

use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::transport::{Car, ENGINE, FUNCTIONAL, TESTER};

pub fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Approximate module names for the F/G series, from public sources. Display only.
pub fn module_name(address: u8) -> &'static str {
    match address {
        0x01 => tr("ACSM (airbags)", "ACSM (zračni jastuci)"),
        0x10 => tr("BDC/ZGW (gateway)", "BDC/ZGW (gateway)"),
        0x12 => tr("DME/DDE (engine)", "DME/DDE (motor)"),
        0x18 => tr("EGS (gearbox)", "EGS (mjenjač)"),
        0x19 => tr("VTG (transfer case)", "VTG (razdjelnik pogona)"),
        0x29 => tr("DSC (brakes/stability)", "DSC (kočnice/stabilnost)"),
        0x30 => tr("EPS (power steering)", "EPS (servo upravljača)"),
        0x40 => tr("BDC (body)", "BDC (karoserija)"),
        0x56 => tr("FZD (roof module)", "FZD (krovni modul)"),
        0x5D => tr("KAFAS (camera)", "KAFAS (kamera)"),
        0x60 => tr("KOMBI (instrument cluster)", "KOMBI (instrumenti)"),
        0x61 => tr("TCB/ATM (telematics)", "TCB/ATM (telematika)"),
        0x63 => tr("HU (head unit)", "HU (glavna jedinica)"),
        0x67 => tr("ZBE (iDrive controller)", "ZBE (iDrive kontroler)"),
        0x72 => tr("SM-FA (driver seat)", "SM-FA (sjedalo vozača)"),
        0x78 => tr("IHKA (climate)", "IHKA (klima)"),
        _ => tr("unknown module", "nepoznat modul"),
    }
}

/// Reads one data identifier and returns its value bytes.
pub fn read_did(car: &mut Car, target: u8, did: u16, timeout: Duration) -> Result<Vec<u8>> {
    let reply = car.request(target, &[0x22, (did >> 8) as u8, did as u8], timeout)?;
    Ok(reply.data[3..].to_vec())
}

/// How an OBD PID is read from the engine module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PidMethod {
    /// OBD mode 01 sent straight to the engine module.
    Obd,
    /// UDS ReadDataByIdentifier, DID 0xF4xx.
    Uds,
    /// OBD mode 01 sent to the functional address 0xDF.
    ObdFunctional,
}

impl PidMethod {
    pub const ALL: [PidMethod; 3] = [PidMethod::Obd, PidMethod::Uds, PidMethod::ObdFunctional];

    pub fn name(self) -> &'static str {
        match self {
            PidMethod::Obd => "obd",
            PidMethod::Uds => "uds",
            PidMethod::ObdFunctional => "obd_f",
        }
    }
}

/// Reads one OBD PID and returns its data bytes, without the header.
pub fn read_pid(
    car: &mut Car,
    engine: u8,
    pid: u8,
    method: PidMethod,
    timeout: Duration,
) -> Result<Vec<u8>> {
    match method {
        PidMethod::Obd => Ok(car.request(engine, &[0x01, pid], timeout)?.data[2..].to_vec()),
        PidMethod::ObdFunctional => Ok(car
            .request_from(FUNCTIONAL, &[0x01, pid], timeout, Some(engine))?
            .data[2..]
            .to_vec()),
        PidMethod::Uds => read_did(car, engine, 0xF400 | pid as u16, timeout),
    }
}

/// Reads the VIN (DID 0xF190) from a module. `None` if the module does not give one.
pub fn read_vin(car: &mut Car, target: u8) -> Result<Option<String>> {
    match read_did(car, target, 0xF190, Duration::from_secs(1)) {
        Ok(raw) if raw.len() >= 17 => Ok(Some(
            String::from_utf8_lossy(&raw[raw.len() - 17..]).into_owned(),
        )),
        Ok(_) | Err(Error::NoResponse(_)) | Err(Error::Negative { .. }) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Addresses of all modules that answer TesterPresent, positively or with a refusal.
pub fn scan_modules(car: &mut Car, mut progress: impl FnMut(u8, usize)) -> Result<Vec<u8>> {
    scan_modules_while(car, |address, found| {
        progress(address, found);
        true
    })
}

/// Like `scan_modules`, but ends early, with what it has found, once `progress`
/// returns `false`. A full scan of a silent car takes about a minute.
pub fn scan_modules_while(
    car: &mut Car,
    mut progress: impl FnMut(u8, usize) -> bool,
) -> Result<Vec<u8>> {
    let mut found = Vec::new();
    for address in 0x01..0xF0u8 {
        if address == TESTER || address == FUNCTIONAL {
            continue;
        }
        match car.request(address, &[0x3E, 0x00], Duration::from_millis(300)) {
            Ok(_) | Err(Error::Negative { .. }) => found.push(address),
            Err(Error::NoResponse(_)) => {}
            Err(e) => return Err(e),
        }
        if !progress(address, found.len()) {
            break;
        }
    }
    Ok(found)
}

/// Does the engine module answer at all? G-series cars need the engine running
/// (or diagnostic mode) before the engine, gearbox and stability modules respond.
pub fn engine_answers(car: &mut Car) -> Result<bool> {
    module_answers(car, ENGINE)
}

/// Whether the module at `target` answers TesterPresent, positively or with a refusal.
pub fn module_answers(car: &mut Car, target: u8) -> Result<bool> {
    match car.request(target, &[0x3E, 0x00], Duration::from_millis(600)) {
        Ok(_) | Err(Error::Negative { .. }) => Ok(true),
        Err(Error::NoResponse(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether a report lacks the engine module: it is not among the modules read, or it
/// gave no answer at all. A module that refused the read did answer. On G-series cars
/// this means the engine is not running, and gearbox and stability are missing too.
pub fn engine_silent(modules: &[Value]) -> bool {
    let answered = |module: &Value| module["address"] == ENGINE && module["silent"] != true;
    !modules.iter().any(answered)
}

/// The last characters of a VIN say the plant and the serial number, which is what
/// makes one car out of many. The first ten say the maker, the model and the year.
const VIN_SERIAL: usize = 7;
/// Stands for each hidden character, on screen, in files and on paper.
pub const VIN_HIDDEN: char = '\u{2022}';

/// What stood for a hidden character in files saved before the dot was chosen.
const VIN_HIDDEN_BEFORE: char = '*';

/// The part of a VIN that is not hidden: all of it when nothing is.
pub fn vin_shown(vin: &str) -> &str {
    vin.trim_end_matches([VIN_HIDDEN, VIN_HIDDEN_BEFORE])
}

/// Hides the serial part of a VIN for sharing.
pub fn mask_vin(vin: &str) -> String {
    let total = vin.chars().count();
    let keep = total.saturating_sub(VIN_SERIAL);
    let shown: String = vin.chars().take(keep).collect();
    shown + &VIN_HIDDEN.to_string().repeat(total - keep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_engine_is_silent_when_absent_or_unanswering_but_not_when_it_refuses() {
        let body = json!({ "address": 0x40 });
        let engine = json!({ "address": ENGINE });
        let refused = json!({ "address": ENGINE, "note": "refused: NRC 0x22" });
        let mute = json!({ "address": ENGINE, "note": "no response", "silent": true });
        assert!(engine_silent(&[]));
        assert!(engine_silent(std::slice::from_ref(&body)));
        assert!(engine_silent(&[body.clone(), mute]));
        assert!(!engine_silent(&[body.clone(), engine]));
        assert!(!engine_silent(&[body, refused]));
    }

    #[test]
    fn masks_the_serial_part_of_a_vin() {
        assert_eq!(mask_vin("TESTVIN0123456789"), "TESTVIN012•••••••");
        assert_eq!(mask_vin("ABC"), "•••");
        assert_eq!(vin_shown("TESTVIN012•••••••"), "TESTVIN012");
        // files saved earlier hid the same characters with stars
        assert_eq!(vin_shown("TESTVIN012*******"), "TESTVIN012");
        assert_eq!(vin_shown("TESTVIN0123456789"), "TESTVIN0123456789");
    }
}
