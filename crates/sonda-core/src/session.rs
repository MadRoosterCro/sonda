//! Connecting to a real or simulated car, shared by every front end.

use std::net::Ipv4Addr;
use std::time::Duration;

use crate::discovery::{find_and_open, ProtocolChoice};
use crate::elm::{ElmLink, Port};
use crate::error::Result;
use crate::i18n::tr;
use crate::serial::SPEEDS;
use crate::sim::{SimLink, SIM_VIN};
use crate::transport::{Car, ENGINE};
use crate::uds::{engine_answers, mask_vin, read_vin};

pub struct Options {
    pub sim: bool,
    pub ip: Option<Ipv4Addr>,
    pub protocol: ProtocolChoice,
    pub hide_vin: bool,
    /// The serial device of an OBD adapter to go through, in place of the cable.
    pub adapter: Option<String>,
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
        if let Some(device) = &self.adapter {
            let mut car = first_answering(|speed| crate::serial::open(device, speed))?;
            // an adapter announces no chassis number, so the engine is asked for it
            let vin = read_vin(&mut car, ENGINE)?;
            let address = device.clone();
            return Ok(Session { car, vin, address });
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

/// The car through the adapter that `open` gives at one of the usual speeds: they
/// are tried in turn until the device greets as an adapter. A device that cannot
/// be opened at all is not tried again.
fn first_answering(mut open: impl FnMut(u32) -> Result<Box<dyn Port>>) -> Result<Car> {
    let mut failed = None;
    for speed in SPEEDS {
        match ElmLink::open(open(speed)?) {
            Ok(link) => return Ok(Car::new(Box::new(link))),
            Err(error) => failed = Some(error),
        }
    }
    Err(failed.unwrap_or(crate::Error::Link("no speed to try".into())))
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
            adapter: None,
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

    #[test]
    fn an_adapter_is_tried_at_each_usual_speed_until_it_greets() {
        use crate::elm::testing::{FakeAdapter, Flaw};
        let mut tried = Vec::new();
        // at the wrong speed the device answers, but not as an adapter
        let mut car = first_answering(|speed| {
            tried.push(speed);
            let flaw = if speed == SPEEDS[1] {
                Flaw::None
            } else {
                Flaw::NotElm
            };
            Ok(Box::new(FakeAdapter::new(flaw)))
        })
        .unwrap();
        assert_eq!(tried, SPEEDS[..2]);
        assert_eq!(
            read_vin(&mut car, ENGINE).unwrap().as_deref(),
            Some(SIM_VIN)
        );
        // no speed works: the last answer is the reason given
        let none = first_answering(|_| Ok(Box::new(FakeAdapter::new(Flaw::NotElm))));
        let reason = "the device is not an ELM327-compatible adapter";
        assert_eq!(none.err(), Some(crate::Error::Link(reason.into())));
        // a device that cannot be opened ends it at once
        let mut opened = 0;
        let gone = first_answering(|_| {
            opened += 1;
            Err(crate::Error::Link("gone".into()))
        });
        assert_eq!(
            (gone.err(), opened),
            (Some(crate::Error::Link("gone".into())), 1)
        );
    }

    #[test]
    fn an_adapter_that_cannot_be_opened_fails_the_connection_and_the_cable_is_not_tried() {
        let mut options = sim(false);
        options.sim = false;
        // a serial device by its name on this system, and not there
        let missing = if cfg!(windows) {
            "COM250"
        } else {
            "/dev/sonda-no-such-adapter"
        };
        options.adapter = Some(missing.into());
        let failed = options.connect(Duration::from_secs(1)).err();
        assert!(matches!(failed, Some(crate::Error::Link(text)) if text.contains("cannot open")));
        // the simulated car needs no adapter
        options.sim = true;
        assert!(options.connect(Duration::from_secs(1)).is_ok());
    }
}
