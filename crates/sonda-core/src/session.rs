//! Connecting to a real or simulated car, shared by every front end.

use std::net::Ipv4Addr;
use std::time::Duration;

use crate::discovery::{find_and_open, ProtocolChoice};
use crate::error::Result;
use crate::i18n::tr;
use crate::sim::{SimLink, SIM_VIN};
use crate::transport::{Car, ENGINE};
use crate::uds::{engine_answers, mask_vin, read_vin};

pub struct Options {
    pub sim: bool,
    pub ip: Option<Ipv4Addr>,
    pub protocol: ProtocolChoice,
    pub hide_vin: bool,
}

pub struct Session {
    pub car: Car,
    /// VIN announced by the gateway during discovery.
    pub vin: Option<String>,
    pub address: String,
}

/// What the car says about itself right after connecting.
pub struct Identity {
    pub link: &'static str,
    pub address: String,
    pub vin_gateway: Option<String>,
    pub vin_engine: Option<String>,
    /// False on G-series cars until the engine runs.
    pub engine_answers: bool,
}

impl Options {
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

    /// The VIN as it may be shown and saved, honouring `hide_vin`.
    pub fn vin(&self, vin: Option<&str>) -> Option<String> {
        vin.map(|v| {
            if self.hide_vin {
                mask_vin(v)
            } else {
                v.to_string()
            }
        })
    }
}

impl Session {
    /// Reads both VINs unmasked; the caller decides how to show them.
    pub fn identify(&mut self) -> Result<Identity> {
        Ok(Identity {
            link: self.car.link_name(),
            address: self.address.clone(),
            vin_gateway: self.vin.clone(),
            vin_engine: read_vin(&mut self.car, ENGINE)?,
            engine_answers: engine_answers(&mut self.car)?,
        })
    }

    /// The gateway's VIN, or the engine module's if the gateway gave none.
    pub fn best_vin(&mut self) -> Result<Option<String>> {
        match self.vin.clone() {
            Some(vin) => Ok(Some(vin)),
            None => read_vin(&mut self.car, ENGINE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim(hide_vin: bool) -> Options {
        Options {
            sim: true,
            ip: None,
            protocol: ProtocolChoice::Auto,
            hide_vin,
        }
    }

    #[test]
    fn identifies_the_simulated_car() {
        let mut session = sim(false).connect(Duration::from_secs(1)).unwrap();
        let id = session.identify().unwrap();
        assert_eq!(id.vin_gateway.as_deref(), Some(SIM_VIN));
        assert_eq!(id.vin_engine.as_deref(), Some(SIM_VIN));
        assert!(id.engine_answers);
    }

    #[test]
    fn hide_vin_masks_and_default_does_not() {
        assert_eq!(sim(true).vin(Some(SIM_VIN)).unwrap(), "SIMULATEDC•••••••");
        assert_eq!(sim(false).vin(Some(SIM_VIN)).unwrap(), SIM_VIN);
        assert_eq!(sim(true).vin(None), None);
    }
}
