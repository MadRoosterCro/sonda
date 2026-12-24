//! The serial device an OBD adapter is behind, opened with the `serialport`
//! library.
//!
//! A paired Bluetooth adapter and a USB one are both a serial device: a file under
//! `/dev/` on macOS and Linux, a numbered `COM` port on Windows. Nothing else is
//! opened. Not tried on a real adapter.

use std::io::{ErrorKind, Read, Write};
use std::time::Duration;

use crate::elm::Port;
use crate::error::{Error, Result};

/// Only serial devices are opened, so nothing else is written to by mistake: on
/// Windows a port named by this and a number, elsewhere a file under this folder.
const DEVICES: &str = if cfg!(windows) { "COM" } else { "/dev/" };
/// The most bytes taken from the device at once.
const CHUNK: usize = 256;
/// The wait the device is opened with; every read sets its own.
const FIRST_WAIT: Duration = Duration::from_millis(100);
const SHORTEST_WAIT: Duration = Duration::from_millis(1);
/// How long a command may take to leave: at the slowest speed it needs a few
/// hundredths of a second.
const WRITE_WAIT: Duration = Duration::from_secs(1);
/// The speeds USB adapters are usually set to, the commonest first. A Bluetooth
/// device ignores the speed.
pub const SPEEDS: [u32; 3] = [38_400, 115_200, 9_600];
/// On macOS a device has two names, and opening this one waits for a signal an
/// adapter never gives.
const WAITING_NAME: &str = "tty.";

fn link(text: impl Into<String>) -> Error {
    Error::Link(text.into())
}

/// Whether `path` names a serial device and nothing that leads elsewhere.
fn device(path: &str) -> bool {
    let name = path.strip_prefix(DEVICES).unwrap_or_default();
    if cfg!(windows) {
        return !name.is_empty() && name.chars().all(|c| c.is_ascii_digit());
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || ['.', '-', '_'].contains(&c);
    !name.is_empty() && !name.starts_with('.') && name.chars().all(plain)
}

/// A serial device the system lists: where it is, what it calls itself, and
/// whether it is on USB, on Bluetooth or something else.
#[derive(Debug, PartialEq, Eq)]
pub struct Listed {
    pub path: String,
    pub name: String,
    pub kind: &'static str,
}

// One listed port as the window shows it, or nothing for a name that cannot be
// opened here. A device with no name of its own goes by the end of its path.
fn listed(port: serialport::SerialPortInfo) -> Option<Listed> {
    let path = port.port_name;
    let waiting = cfg!(target_os = "macos") && path.contains(&format!("/{WAITING_NAME}"));
    if !device(&path) || waiting {
        return None;
    }
    let last = path.rsplit('/').next().unwrap_or(&path).to_string();
    let (kind, own) = match port.port_type {
        serialport::SerialPortType::UsbPort(usb) => ("usb", usb.product.or(usb.manufacturer)),
        serialport::SerialPortType::BluetoothPort => ("bluetooth", None),
        _ => ("other", None),
    };
    let name = own.filter(|name| !name.trim().is_empty()).unwrap_or(last);
    Some(Listed { path, name, kind })
}

/// The serial devices an adapter could be behind, as the system lists them now.
/// Nothing is opened. A system that cannot list them gives none.
pub fn devices() -> Vec<Listed> {
    let ports = serialport::available_ports().unwrap_or_default();
    ports.into_iter().filter_map(listed).collect()
}

/// Why the system did not open a device, and what it said. `reason` is `missing`,
/// `busy`, `denied` or `other`.
#[derive(Debug, PartialEq)]
pub struct Refused {
    pub reason: &'static str,
    pub system: String,
}

// The reason behind the library's kind of error. On Unix it gives a device that
// another program holds as no device; on Windows that kind is also a device that
// is not there, so nothing is told from it.
fn reason_of(kind: &serialport::ErrorKind) -> &'static str {
    use serialport::ErrorKind::{Io, NoDevice};
    match kind {
        Io(ErrorKind::NotFound) => "missing",
        Io(ErrorKind::PermissionDenied) => "denied",
        NoDevice if cfg!(unix) => "busy",
        _ => "other",
    }
}

/// Opens the device at `path`. The speed matters only to a USB adapter.
pub fn open(path: &str, speed: u32) -> Result<Box<dyn Port>> {
    open_noting(path, speed, &mut None)
}

/// Opens the device as `open` does, and when the system refuses it, leaves in
/// `refused` why. A path that is not tried at all leaves nothing.
pub fn open_noting(path: &str, speed: u32, refused: &mut Option<Refused>) -> Result<Box<dyn Port>> {
    if !device(path) {
        return Err(link(format!(
            "{path} is not a serial device ({DEVICES}...)"
        )));
    }
    if cfg!(target_os = "macos") && path[DEVICES.len()..].starts_with(WAITING_NAME) {
        let other = path.replacen(WAITING_NAME, "cu.", 1);
        return Err(link(format!("use the other name of this device: {other}")));
    }
    open_port(path, speed).map_err(|error| {
        let system = error.to_string();
        let text = link(format!("cannot open {path}: {system}"));
        let reason = reason_of(&error.kind);
        *refused = Some(Refused { reason, system });
        text
    })
}

/// What is read and written, with the one wait the library has for both.
trait Wire: Read + Write + Send {
    fn wait(&mut self, wait: Duration) -> std::io::Result<()>;
}

impl Wire for Box<dyn serialport::SerialPort> {
    fn wait(&mut self, wait: Duration) -> std::io::Result<()> {
        self.set_timeout(wait).map_err(std::io::Error::from)
    }
}

/// The opened device. A read waits no longer than it is told to.
struct Serial<W: Wire>(W);

/// Raw bytes both ways at `speed`, eight data bits, no parity, one stop bit: what
/// the library sets unless told otherwise, and what the adapters use.
fn open_port(path: &str, speed: u32) -> std::result::Result<Box<dyn Port>, serialport::Error> {
    let port = serialport::new(path, speed).timeout(FIRST_WAIT).open()?;
    Ok(Box::new(Serial(port)))
}

impl<W: Wire> Port for Serial<W> {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let failed =
            |e: &dyn std::fmt::Display| link(format!("the adapter cannot be written to: {e}"));
        // the library's one wait bounds a write too, and the last read may have
        // left it at next to nothing
        self.0.wait(WRITE_WAIT).map_err(|e| failed(&e))?;
        self.0.write_all(bytes).map_err(|e| failed(&e))
    }

    fn read(&mut self, wait: Duration) -> Result<Vec<u8>> {
        let gone = |e: &dyn std::fmt::Display| link(format!("the adapter is gone: {e}"));
        // the library takes a wait of nothing as no wait at all
        let wait = wait.max(SHORTEST_WAIT);
        self.0.wait(wait).map_err(|e| gone(&e))?;
        let mut chunk = [0u8; CHUNK];
        match self.0.read(&mut chunk) {
            // a wait that ran out is an error below: nothing to read is the end
            Ok(0) => Err(gone(&"it gives nothing more")),
            Ok(count) => Ok(chunk[..count].to_vec()),
            Err(e) if [ErrorKind::TimedOut, ErrorKind::Interrupted].contains(&e.kind()) => {
                Ok(Vec::new())
            }
            Err(e) => Err(gone(&e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_devices_are_named_and_only_those_that_can_be_opened() {
        use serialport::{SerialPortInfo, SerialPortType, UsbPortInfo};
        let at = |name: &str| format!("{DEVICES}{name}");
        let port = |name: &str, port_type| SerialPortInfo {
            port_name: at(name),
            port_type,
        };
        let usb = |product: Option<&str>| {
            SerialPortType::UsbPort(UsbPortInfo {
                vid: 0,
                pid: 0,
                serial_number: None,
                manufacturer: Some("Maker".into()),
                product: product.map(str::to_string),
            })
        };
        let (first, second) = if cfg!(windows) {
            ("3", "4")
        } else {
            ("cu.one", "cu.two")
        };
        let told = listed(port(first, usb(Some("OBD cable")))).unwrap();
        assert_eq!((told.name.as_str(), told.kind), ("OBD cable", "usb"));
        assert_eq!(told.path, at(first));
        // without a product the maker names it; without either, the end of the path
        assert_eq!(listed(port(first, usb(None))).unwrap().name, "Maker");
        let plain = listed(port(second, SerialPortType::BluetoothPort)).unwrap();
        // on Windows the whole name is the end of the path
        let last = if cfg!(windows) {
            at(second)
        } else {
            second.to_string()
        };
        assert_eq!((plain.name, plain.kind), (last, "bluetooth"));
        assert_eq!(
            listed(port(second, SerialPortType::Unknown)).unwrap().kind,
            "other"
        );
        // a name that is not a serial device here is left out
        let odd = SerialPortInfo {
            port_name: "nowhere/x y".into(),
            port_type: SerialPortType::Unknown,
        };
        assert_eq!(listed(odd), None);
        if cfg!(target_os = "macos") {
            assert_eq!(listed(port("tty.one", SerialPortType::Unknown)), None);
        }
    }

    #[test]
    fn why_a_device_did_not_open_is_told_from_what_the_system_said() {
        use serialport::ErrorKind::{InvalidInput, Io, NoDevice, Unknown};
        assert_eq!(reason_of(&Io(ErrorKind::NotFound)), "missing");
        assert_eq!(reason_of(&Io(ErrorKind::PermissionDenied)), "denied");
        // held by another program on Unix; on Windows it may as well not be there
        let held = if cfg!(unix) { "busy" } else { "other" };
        assert_eq!(reason_of(&NoDevice), held);
        for kind in [InvalidInput, Unknown, Io(ErrorKind::TimedOut)] {
            assert_eq!(reason_of(&kind), "other");
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_a_plain_device_file_is_opened() {
        assert!(device("/dev/cu.OBDII-SerialPort"));
        assert!(device("/dev/ttyUSB0"));
        for path in [
            "",
            "/dev/",
            "/dev/../etc/passwd",
            "/dev/a/b",
            "/tmp/file",
            "/dev/.x",
            "cu.x",
        ] {
            assert!(!device(path), "{path}");
            assert!(
                matches!(open(path, SPEEDS[0]), Err(Error::Link(_))),
                "{path}"
            );
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_name_that_would_wait_forever_is_refused_with_the_other_one() {
        let waiting = open("/dev/tty.OBDII-SerialPort", SPEEDS[0]).err();
        let hint = "use the other name of this device: /dev/cu.OBDII-SerialPort";
        assert_eq!(waiting, Some(link(hint)));
    }

    #[cfg(unix)]
    #[test]
    fn a_device_that_is_not_there_is_a_failed_connection() {
        let missing = open("/dev/sonda-no-such-adapter", SPEEDS[0]);
        assert!(matches!(missing, Err(Error::Link(text)) if text.contains("cannot open")));
    }

    #[cfg(unix)]
    #[test]
    fn a_device_that_is_no_terminal_is_a_failed_connection() {
        // it is a file, but it has no line settings to change
        let null = open("/dev/null", SPEEDS[0]);
        assert!(matches!(null, Err(Error::Link(text)) if text.contains("cannot open")));
    }

    #[cfg(unix)]
    #[test]
    fn bytes_pass_both_ways_a_quiet_device_gives_nothing_and_a_gone_one_is_an_error() {
        let (mut far, near) = serialport::TTYPort::pair().unwrap();
        let near: Box<dyn serialport::SerialPort> = Box::new(near);
        let mut port = Serial(near);
        let brief = Duration::from_millis(30);
        assert_eq!(port.read(brief), Ok(Vec::new()));
        // a read with no wait left must not leave the next write without time
        assert_eq!(port.read(Duration::ZERO), Ok(Vec::new()));
        port.write(b"ATZ\r").unwrap();
        let mut asked = [0u8; 4];
        far.read_exact(&mut asked).unwrap();
        assert_eq!(&asked, b"ATZ\r");
        far.write_all(b"ELM327\r>").unwrap();
        assert_eq!(port.read(brief), Ok(b"ELM327\r>".to_vec()));
        drop(far);
        let gone = port.read(brief);
        assert!(
            matches!(&gone, Err(Error::Link(text)) if text.contains("gone")),
            "{gone:?}"
        );
    }

    /// A wire that notes the wait it had at each read and write, and has nothing
    /// more to give.
    #[derive(Default)]
    struct Ended {
        wait: Duration,
        waits: Vec<Duration>,
    }

    impl Wire for &mut Ended {
        fn wait(&mut self, wait: Duration) -> std::io::Result<()> {
            self.wait = wait;
            Ok(())
        }
    }

    impl Read for &mut Ended {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            self.waits.push(self.wait);
            Ok(0)
        }
    }

    impl Write for &mut Ended {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.waits.push(self.wait);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_device_with_nothing_more_to_give_is_gone_and_each_way_gets_its_own_wait() {
        let mut ended = Ended::default();
        let mut port = Serial(&mut ended);
        let gone = port.read(Duration::ZERO);
        assert!(
            matches!(&gone, Err(Error::Link(text)) if text.contains("gone")),
            "{gone:?}"
        );
        port.write(b"ATZ\r").unwrap();
        // no read without a wait, and a write does not inherit the read's
        assert_eq!(ended.waits, [SHORTEST_WAIT, WRITE_WAIT]);
    }

    #[cfg(windows)]
    #[test]
    fn only_a_numbered_port_is_opened() {
        for path in [
            "",
            "COM",
            "COMX",
            "COM3\\..\\x",
            "\\\\.\\pipe\\x",
            "C:\\file",
            "/dev/x",
        ] {
            assert!(!device(path), "{path}");
            assert!(
                matches!(open(path, SPEEDS[0]), Err(Error::Link(_))),
                "{path}"
            );
        }
        assert!(device("COM3") && device("COM12"));
    }
}
