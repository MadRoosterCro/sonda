//! The serial device an OBD adapter is behind, without a library for it.
//!
//! On macOS and Linux a paired Bluetooth adapter and a USB one are both a device
//! file. It is opened for reading and writing and put into raw mode with the
//! system's own `stty`, the way the system's `caffeinate` is used elsewhere. A
//! thread reads it, so that waiting for the adapter can end on time. Other systems
//! are not supported yet. Not tried on a real adapter.

use std::time::Duration;

use crate::elm::Port;
use crate::error::{Error, Result};

/// Only device files are opened: nothing else is written to by mistake.
const DEVICES: &str = "/dev/";
/// The speeds USB adapters are usually set to, the commonest first. A Bluetooth
/// device ignores the speed.
pub const SPEEDS: [u32; 3] = [38_400, 115_200, 9_600];
/// On macOS a device has two names, and opening this one waits for a signal an
/// adapter never gives.
const WAITING_NAME: &str = "tty.";

fn link(text: impl Into<String>) -> Error {
    Error::Link(text.into())
}

/// Whether `path` names a device file and nothing that leads elsewhere.
fn device(path: &str) -> bool {
    let name = path.strip_prefix(DEVICES).unwrap_or_default();
    let plain = |c: char| c.is_ascii_alphanumeric() || ['.', '-', '_'].contains(&c);
    !name.is_empty() && !name.starts_with('.') && name.chars().all(plain)
}

/// Opens the device at `path`. The speed matters only to a USB adapter.
pub fn open(path: &str, speed: u32) -> Result<Box<dyn Port>> {
    if !device(path) {
        return Err(link(format!(
            "{path} is not a serial device under {DEVICES}"
        )));
    }
    if cfg!(target_os = "macos") && path[DEVICES.len()..].starts_with(WAITING_NAME) {
        let other = path.replacen(WAITING_NAME, "cu.", 1);
        return Err(link(format!("use the other name of this device: {other}")));
    }
    system::open(path, speed)
}

#[cfg(unix)]
mod system {
    use super::*;
    use std::fs::File;
    use std::io::{ErrorKind, Read, Write};
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
    use std::sync::Arc;
    use std::time::Instant;

    const STTY: &str = "/bin/stty";
    /// How `stty` is told which device to set.
    const DEVICE_FLAG: &str = if cfg!(target_os = "macos") {
        "-f"
    } else {
        "-F"
    };
    const CHUNK: usize = 256;
    /// A read with nothing to give comes back after a tenth of a second. One that
    /// comes back sooner than this means the device is gone, once it has done so
    /// this many times in a row.
    const EMPTY_AT_LEAST: Duration = Duration::from_millis(20);
    const EMPTY_TOO_SOON: usize = 20;

    pub struct Serial {
        file: File,
        heard: Receiver<Vec<u8>>,
        closed: Arc<AtomicBool>,
    }

    /// Raw bytes both ways and no echo; a read gives up after a tenth of a second,
    /// so the reading thread can see that the port was closed.
    fn set_raw(path: &str, speed: u32) -> Result<()> {
        let speed = speed.to_string();
        let settings = ["raw", "-echo", "clocal", "min", "0", "time", "1"];
        let stty = Command::new(STTY)
            .args([DEVICE_FLAG, path, speed.as_str()])
            .args(settings)
            .status();
        match stty {
            Ok(status) if status.success() => Ok(()),
            _ => Err(link(format!("cannot set up the serial device {path}"))),
        }
    }

    fn listen(mut file: File, closed: Arc<AtomicBool>) -> Receiver<Vec<u8>> {
        let (heard, listener) = channel();
        std::thread::spawn(move || {
            let mut chunk = [0u8; CHUNK];
            let mut too_soon = 0;
            while !closed.load(Ordering::Relaxed) && too_soon < EMPTY_TOO_SOON {
                let asked = Instant::now();
                match file.read(&mut chunk) {
                    Ok(0) if asked.elapsed() < EMPTY_AT_LEAST => too_soon += 1,
                    Ok(0) => too_soon = 0,
                    Ok(count) if heard.send(chunk[..count].to_vec()).is_ok() => too_soon = 0,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    // the device is gone or nobody listens any more
                    _ => break,
                }
            }
        });
        listener
    }

    pub fn open(path: &str, speed: u32) -> Result<Box<dyn Port>> {
        let opened = File::options().read(true).write(true).open(path);
        let file = opened.map_err(|e| link(format!("cannot open {path}: {e}")))?;
        // set while it is open: a device forgets its settings when it is closed
        set_raw(path, speed)?;
        let reader = file.try_clone().map_err(|e| link(format!("{path}: {e}")))?;
        let closed = Arc::new(AtomicBool::new(false));
        let heard = listen(reader, closed.clone());
        Ok(Box::new(Serial {
            file,
            heard,
            closed,
        }))
    }

    impl Port for Serial {
        fn write(&mut self, bytes: &[u8]) -> Result<()> {
            let sent = self.file.write_all(bytes).and_then(|()| self.file.flush());
            sent.map_err(|e| link(format!("the adapter cannot be written to: {e}")))
        }

        fn read(&mut self, wait: Duration) -> Result<Vec<u8>> {
            match self.heard.recv_timeout(wait) {
                Ok(bytes) => Ok(bytes),
                Err(RecvTimeoutError::Timeout) => Ok(Vec::new()),
                Err(RecvTimeoutError::Disconnected) => Err(link("the adapter is gone")),
            }
        }
    }

    impl Drop for Serial {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(not(unix))]
mod system {
    use super::*;

    pub fn open(_path: &str, _speed: u32) -> Result<Box<dyn Port>> {
        Err(link("serial adapters are not supported on this system yet"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_device_that_is_no_terminal_cannot_be_set_up() {
        // it opens, but it has no line settings to change
        let null = open("/dev/null", SPEEDS[0]);
        assert!(matches!(null, Err(Error::Link(text)) if text.contains("cannot set up")));
    }
}
