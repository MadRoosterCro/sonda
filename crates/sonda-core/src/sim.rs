//! A simulated car, for trying the tool and for tests. All its data is made up.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::safety::check_request;
use crate::transport::{Link, ENGINE, FUNCTIONAL, GEARBOX};

pub const SIM_VIN: &str = "SIMULATEDCAR00001";
/// What the connection to the simulated car is called.
pub const LINK_NAME: &str = "simulation";

const MODULES: [u8; 6] = [0x10, ENGINE, GEARBOX, 0x29, 0x40, 0x60];

pub struct SimLink {
    start: Instant,
    queue: VecDeque<(u8, Vec<u8>)>,
}

impl Default for SimLink {
    fn default() -> Self {
        Self::new()
    }
}

impl SimLink {
    pub fn new() -> Self {
        SimLink {
            start: Instant::now(),
            queue: VecDeque::new(),
        }
    }
}

fn negative(sid: u8, nrc: u8) -> Vec<u8> {
    vec![0x7F, sid, nrc]
}

/// `(rpm, speed km/h, pedal %)` of a repeating 40 second drive.
fn drive(t: f64) -> (f64, f64, f64) {
    let phase = t % 40.0;
    if phase < 8.0 {
        (800.0, 0.0, 0.0)
    } else if phase < 28.0 {
        // three gears, each run out to 4000 rpm; inside a gear engine speed follows
        // road speed, as it does in a car
        let x = (phase - 8.0) / 20.0;
        let speed = 30.0 + 110.0 * x;
        let top = [30.0 + 110.0 / 3.0, 30.0 + 220.0 / 3.0, 140.0];
        let gear = ((x * 3.0) as usize).min(2);
        (4000.0 * speed / top[gear], speed, 100.0)
    } else {
        (1500.0, 140.0 - 110.0 * (phase - 28.0) / 12.0, 0.0)
    }
}

/// Boost control: commanded follows the pedal at once, actual builds up over 6
/// seconds and stays a little short, so a recording has something to analyse.
fn boost(t: f64, pedal: f64) -> Vec<u8> {
    let built = ((t % 40.0 - 8.0) / 6.0).clamp(0.0, 1.0);
    let commanded = 100.0 + pedal * 1.6;
    let actual = 100.0 + pedal * 1.6 * 0.94 * built;
    let mut data = vec![0b0000_0011];
    data.extend(be16(commanded * 32.0));
    data.extend(be16(actual * 32.0));
    data.extend([0; 5]);
    data
}

fn be16(v: f64) -> Vec<u8> {
    (v.clamp(0.0, 65535.0) as u16).to_be_bytes().to_vec()
}

fn byte(v: f64) -> Vec<u8> {
    vec![v.clamp(0.0, 255.0) as u8]
}

/// Data bytes of an OBD PID, or `None` if the simulated engine does not support it.
fn pid_data(pid: u8, t: f64) -> Option<Vec<u8>> {
    let (rpm, speed, pedal) = drive(t);
    Some(match pid {
        0x04 => byte(pedal * 0.9 * 2.55),
        0x05 => byte(88.0 + 40.0),
        0x0B => byte(100.0 + pedal * 1.5),
        0x0C => be16(rpm * 4.0),
        0x0D => byte(speed),
        0x0F => byte(25.0 + 40.0),
        0x10 => be16(rpm / 25.0 * 100.0),
        0x11 => byte(10.0 * 2.55),
        0x33 => byte(100.0),
        0x42 => be16(14200.0),
        0x49 => byte((14.5 + pedal * 0.76) * 2.55),
        0x5C => byte(95.0 + 40.0),
        0x70 => boost(t, pedal),
        _ => return None,
    })
}

fn svk(address: u8) -> Vec<u8> {
    let (date, entries): ([u8; 3], &[[u8; 8]]) = match address {
        ENGINE => (
            [0x25, 0x03, 0x10],
            &[
                [0x08, 0, 0, 0x40, 0xC5, 7, 33, 0],
                [0x08, 0, 0, 0x78, 0xE6, 7, 33, 18],
            ],
        ),
        GEARBOX => (
            [0x22, 0x11, 0x05],
            &[
                [0x08, 0, 0, 0x5F, 0x6F, 50, 93, 0],
                [0x0D, 0, 0, 0x76, 0x22, 93, 178, 14],
            ],
        ),
        _ => ([0x22, 0x11, 0x05], &[[0x01, 0, 0, 0x10, address, 1, 0, 0]]),
    };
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
    entries.iter().for_each(|e| d.extend_from_slice(e));
    d
}

fn read_did(address: u8, data: &[u8], t: f64) -> Vec<u8> {
    let mut reply = vec![0x62, data[1], data[2]];
    match (data[1], data[2]) {
        (0xF1, 0x90) => reply.extend_from_slice(SIM_VIN.as_bytes()),
        (0xF1, 0x01) => reply.extend(svk(address)),
        (0xF4, pid) if address == ENGINE => match pid_data(pid, t) {
            Some(d) => reply.extend(d),
            None => return negative(0x22, 0x31),
        },
        _ => return negative(0x22, 0x31),
    }
    reply
}

fn read_faults(address: u8, data: &[u8]) -> Vec<u8> {
    if data.get(1) != Some(&0x02) {
        return negative(0x19, 0x31);
    }
    let mut reply = vec![0x59, 0x02, 0xFF];
    match address {
        ENGINE => reply.extend_from_slice(&[0x25, 0x5C, 0x00, 0x2F, 0x24, 0x1A, 0x00, 0x28]),
        0x40 => reply.extend_from_slice(&[0x80, 0x40, 0x81, 0x28]),
        _ => {}
    }
    reply
}

fn calibration(address: u8, data: &[u8]) -> Vec<u8> {
    let cvn: [u8; 4] = if address == ENGINE {
        [0x12, 0x34, 0xAB, 0xCD]
    } else {
        [0x55, 0x66, 0x77, 0x88]
    };
    match (address, data.get(1)) {
        (ENGINE | GEARBOX, Some(0x04)) => {
            let mut reply = vec![0x49, 0x04, 0x01];
            reply.extend(format!("{:<16}", "SIMCAL0001").bytes());
            reply
        }
        (ENGINE | GEARBOX, Some(0x06)) => [&[0x49, 0x06, 0x01][..], &cvn].concat(),
        _ => negative(0x09, 0x31),
    }
}

fn live(address: u8, data: &[u8], t: f64) -> Vec<u8> {
    match (address == ENGINE).then(|| pid_data(data[1], t)).flatten() {
        Some(d) => [&[0x41, data[1]][..], &d].concat(),
        None => negative(0x01, 0x31),
    }
}

fn respond(target: u8, data: &[u8], t: f64) -> Option<(u8, Vec<u8>)> {
    let address = match target {
        FUNCTIONAL if data[0] == 0x01 => ENGINE,
        FUNCTIONAL => return None,
        other => other,
    };
    if !MODULES.contains(&address) {
        return None;
    }
    let reply = match data[0] {
        0x3E => vec![0x7E, 0x00],
        0x10 => vec![0x50, data[1] & 0x7F, 0x00, 0x32, 0x01, 0xF4],
        0x22 => read_did(address, data, t),
        0x19 => read_faults(address, data),
        0x09 => calibration(address, data),
        0x01 => live(address, data, t),
        sid => negative(sid, 0x11),
    };
    Some((address, reply))
}

impl Link for SimLink {
    fn name(&self) -> &'static str {
        LINK_NAME
    }

    fn send(&mut self, target: u8, data: &[u8]) -> Result<()> {
        check_request(data)?;
        if let Some(reply) = respond(target, data, self.start.elapsed().as_secs_f64()) {
            self.queue.push_back(reply);
        }
        Ok(())
    }

    fn recv(&mut self, _timeout: Duration) -> Result<(u8, Vec<u8>)> {
        self.queue
            .pop_front()
            .ok_or_else(|| Error::NoResponse("timed out".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::Car;

    #[test]
    fn the_simulated_engine_follows_road_speed_inside_a_gear() {
        let ratio = |t: f64| drive(t).1 / drive(t).0;
        // 9 s and 14 s are in first gear, 16 s and 21 s in second
        assert!((ratio(9.0) - ratio(14.0)).abs() < 1e-9);
        assert!((ratio(16.0) - ratio(21.0)).abs() < 1e-9);
        assert!(ratio(16.0) > ratio(14.0) * 1.2);
        assert!((drive(27.999).0 - 4000.0).abs() < 5.0);
    }
    use crate::{faults, uds, versions};

    fn car() -> Car {
        Car::new(Box::new(SimLink::new()))
    }

    #[test]
    fn finds_all_simulated_modules_and_the_vin() {
        let mut car = car();
        assert_eq!(
            uds::scan_modules(&mut car, |_, _| {}).unwrap(),
            MODULES.to_vec()
        );
        assert_eq!(
            uds::read_vin(&mut car, ENGINE).unwrap().as_deref(),
            Some(SIM_VIN)
        );
        assert_eq!(uds::read_vin(&mut car, 0x77).unwrap(), None);
    }

    #[test]
    fn a_scan_ends_early_when_told_to() {
        let mut car = car();
        let mut last = 0;
        let found = uds::scan_modules_while(&mut car, |address, _| {
            last = address;
            address < 0x20
        })
        .unwrap();
        assert_eq!(found, vec![0x10, 0x12, 0x18]);
        assert_eq!(last, 0x20);
    }

    #[test]
    fn a_fault_read_can_be_stopped_during_the_scan_and_between_modules() {
        use crate::progress::Progress;
        let mut car = car();
        let during_scan = faults::read_all(&mut car, |step| {
            !matches!(step, Progress::Scan { address: 0x30, .. })
        });
        assert_eq!(during_scan.unwrap_err(), crate::Error::Stopped);
        let mut read = 0;
        let between = faults::read_all(&mut car, |step| {
            if matches!(step, Progress::Read { .. }) {
                read += 1;
            }
            read < 2
        });
        assert_eq!(between.unwrap_err(), crate::Error::Stopped);
        assert_eq!(read, 2);
        // saying no after the last module changes nothing: the read is complete
        let done = faults::read_all(&mut car, |step| {
            !matches!(step, Progress::Read { done: 6, .. })
        });
        assert_eq!(done.unwrap().len(), 6);
    }

    #[test]
    fn reads_faults_without_clearing_anything() {
        let mut car = car();
        let modules = faults::read_all(&mut car, |_| true).unwrap();
        assert_eq!(faults::count(&modules), 3);
        let engine = modules.iter().find(|m| m["address"] == 0x12).unwrap();
        assert_eq!(engine["faults"][0]["code"], "255C00");
        assert_eq!(engine["faults"][0]["kind"], "active");
        assert_eq!(engine["faults"][0]["lamp"], false);
        // reading twice gives the same result: the read did not change the memory
        assert_eq!(
            faults::count(&faults::read_all(&mut car, |_| true).unwrap()),
            3
        );
    }

    #[test]
    fn reads_versions_and_compares_programming_dates() {
        let mut car = car();
        let engine = versions::read_module(&mut car, ENGINE).unwrap();
        let gearbox = versions::read_module(&mut car, GEARBOX).unwrap();
        assert_eq!(engine["date"], "2025-03-10");
        assert_eq!(gearbox["date"], "2022-11-05");
        assert_eq!(engine["calid"][0], "SIMCAL0001");
        assert_eq!(engine["cvn"][0], "1234ABCD");
        let verdict = versions::compare(engine["date"].as_str(), gearbox["date"].as_str());
        assert!(matches!(
            verdict,
            versions::Verdict::GearboxBeforeEngine { .. }
        ));
    }
}
