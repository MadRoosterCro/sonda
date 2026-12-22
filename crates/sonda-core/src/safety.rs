//! The read-only allowlist.
//!
//! Every request to the car passes through [`check_request`]. Anything that is not
//! explicitly allowed is rejected and never reaches the network.
//!
//! Allowed:
//! - `0x01` OBD mode 01 (live data)
//! - `0x09` OBD mode 09 (vehicle information)
//! - `0x10` DiagnosticSessionControl, sessions `0x01` (default) and `0x03` (extended) only
//! - `0x19` ReadDTCInformation
//! - `0x1A` ReadEcuIdentification
//! - `0x22` ReadDataByIdentifier
//! - `0x3E` TesterPresent
//!
//! Everything else is forbidden, including `0x04` and `0x14` (clear faults), `0x11` (reset),
//! `0x27` (security access), `0x2E` (write), `0x2F` (actuator control), `0x31` (routines)
//! and `0x34`-`0x37` (flashing).

use crate::error::{Error, Result};

const ALLOWED_SESSIONS: [u8; 2] = [0x01, 0x03];

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

/// Name of an allowed service, or `None` if the service is not allowed.
pub fn allowed_service(sid: u8) -> Option<&'static str> {
    Some(match sid {
        0x01 => "OBD mode 01 (live data)",
        0x09 => "OBD mode 09 (vehicle information)",
        0x10 => "DiagnosticSessionControl",
        0x19 => "ReadDTCInformation",
        0x1A => "ReadEcuIdentification",
        0x22 => "ReadDataByIdentifier",
        0x3E => "TesterPresent",
        _ => return None,
    })
}

/// Only used to make the error message clearer.
fn forbidden_name(sid: u8) -> &'static str {
    match sid {
        0x04 => "OBD mode 04 (CLEAR FAULTS)",
        0x08 => "OBD mode 08 (control)",
        0x11 => "ECUReset",
        0x14 => "ClearDiagnosticInformation (CLEAR FAULTS)",
        0x23 => "ReadMemoryByAddress",
        0x27 => "SecurityAccess",
        0x28 => "CommunicationControl",
        0x2C => "DynamicallyDefineDataIdentifier",
        0x2E => "WriteDataByIdentifier",
        0x2F => "InputOutputControlByIdentifier",
        0x31 => "RoutineControl",
        0x34 => "RequestDownload",
        0x35 => "RequestUpload",
        0x36 => "TransferData",
        0x37 => "RequestTransferExit",
        0x3D => "WriteMemoryByAddress",
        0x85 => "ControlDTCSetting",
        0x87 => "LinkControl",
        _ => "unknown service",
    }
}

/// Returns `Ok(())` if the request may be sent, otherwise [`Error::Forbidden`].
pub fn check_request(data: &[u8]) -> Result<()> {
    let Some(&sid) = data.first() else {
        return Err(Error::Forbidden("empty request".into()));
    };
    if allowed_service(sid).is_none() {
        return Err(Error::Forbidden(format!(
            "service 0x{sid:02X} ({}) is not allowed; request {} was not sent",
            forbidden_name(sid),
            hex(data)
        )));
    }
    let bad = |what: &str| {
        Err(Error::Forbidden(format!(
            "{what}; request {} was not sent",
            hex(data)
        )))
    };
    let n = data.len();
    let sub = data.get(1).map_or(0xFF, |s| s & 0x7F);
    match sid {
        0x10 if n != 2 || !ALLOWED_SESSIONS.contains(&sub) => {
            bad("only sessions 0x01 and 0x03 are allowed")
        }
        0x3E if n != 2 || sub != 0x00 => bad("malformed TesterPresent"),
        0x22 if n < 3 || n % 2 != 1 => bad("malformed ReadDataByIdentifier"),
        0x19 if n < 2 => bad("malformed ReadDTCInformation"),
        0x1A if n != 2 => bad("malformed ReadEcuIdentification"),
        0x01 | 0x09 if !(2..=7).contains(&n) => bad("malformed OBD request"),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_are_allowed() {
        for req in [
            &[0x01, 0x0C][..],
            &[0x09, 0x02],
            &[0x10, 0x01],
            &[0x10, 0x03],
            &[0x10, 0x83],
            &[0x19, 0x02, 0xAF],
            &[0x1A, 0x80],
            &[0x22, 0xF1, 0x90],
            &[0x22, 0xF1, 0x90, 0xF1, 0x01],
            &[0x3E, 0x00],
            &[0x3E, 0x80],
        ] {
            assert!(check_request(req).is_ok(), "{req:02x?}");
        }
    }

    #[test]
    fn every_other_service_is_blocked() {
        for sid in 0u8..=0xFF {
            let blocked = check_request(&[sid, 0x01, 0x00]).is_err()
                && check_request(&[sid, 0x01]).is_err()
                && check_request(&[sid, 0x00]).is_err();
            if allowed_service(sid).is_none() {
                assert!(blocked, "service 0x{sid:02X} must be blocked");
            }
        }
    }

    #[test]
    fn writes_clears_and_flashing_are_blocked() {
        for req in [
            &[0x04][..],               // OBD clear faults
            &[0x14, 0xFF, 0xFF, 0xFF], // UDS clear faults
            &[0x11, 0x01],             // reset
            &[0x27, 0x01],             // security access
            &[0x2E, 0xF1, 0x90, 0x41], // write
            &[0x2F, 0x10, 0x00, 0x03], // actuator control
            &[0x31, 0x01, 0xFF, 0x00], // routine
            &[0x34, 0x00, 0x44],       // flash download
            &[0x36, 0x01, 0x00],       // flash data
            &[0x85, 0x02],             // DTC setting off
            &[0x10, 0x02],             // programming session
            &[0x10, 0x41],             // coding session
            &[],                       // empty
            &[0x22, 0xF1],             // malformed read
            &[0x3E, 0x01],             // malformed tester present
        ] {
            assert!(
                matches!(check_request(req), Err(Error::Forbidden(_))),
                "{req:02x?}"
            );
        }
    }
}
