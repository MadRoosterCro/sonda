//! What every command shares: how to connect and where to save.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use sonda_core::discovery::{find_and_open, ProtocolChoice};
use sonda_core::i18n::tr;
use sonda_core::sim::{SimLink, SIM_VIN};
use sonda_core::uds::mask_vin;
use sonda_core::{Car, Error, Result};

pub struct Ctx {
    pub sim: bool,
    pub ip: Option<Ipv4Addr>,
    pub protocol: ProtocolChoice,
    pub out: PathBuf,
    pub hide_vin: bool,
}

pub struct Session {
    pub car: Car,
    /// VIN announced by the gateway during discovery.
    pub vin: Option<String>,
    pub address: String,
}

impl Ctx {
    pub fn connect(&self, timeout: Duration) -> Result<Session> {
        if self.sim {
            let car = Car::new(Box::new(SimLink::new()));
            let address = tr("simulation", "simulacija").to_string();
            return Ok(Session {
                car,
                vin: Some(SIM_VIN.into()),
                address,
            });
        }
        let (car, vehicle) = find_and_open(timeout, self.ip, self.protocol)?;
        Ok(Session {
            car,
            vin: vehicle.vin,
            address: vehicle.ip.to_string(),
        })
    }

    /// Like `connect`, but explains what to do when the car is not reachable.
    pub fn connect_or_hint(&self) -> Result<Session> {
        self.connect(Duration::from_secs(3)).inspect_err(|_| {
            eprintln!(
                "{}",
                tr("First run:   sonda check", "Prvo pokreni:   sonda check")
            );
        })
    }

    /// The VIN as it may be shown and saved, honouring `--hide-vin`.
    pub fn vin(&self, vin: Option<&str>) -> Option<String> {
        vin.map(|v| {
            if self.hide_vin {
                mask_vin(v)
            } else {
                v.to_string()
            }
        })
    }

    pub fn vin_text(&self, vin: Option<&str>) -> String {
        self.vin(vin)
            .unwrap_or_else(|| tr("(not received)", "(nije dobiven)").to_string())
    }

    /// `faults_20261222_130509.json`, with `SIM_` added for simulated data.
    pub fn file_path(&self, kind: &str, extension: &str) -> PathBuf {
        let sim = if self.sim { "SIM_" } else { "" };
        let stamp = sonda_core::clock::file_stamp();
        self.out.join(format!("{kind}_{sim}{stamp}.{extension}"))
    }

    pub fn save(&self, path: &PathBuf, content: &str) -> Result<()> {
        let fail = |e: std::io::Error| Error::Io(format!("{}: {e}", path.display()));
        std::fs::create_dir_all(&self.out).map_err(fail)?;
        std::fs::write(path, content).map_err(fail)
    }
}

pub fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}
