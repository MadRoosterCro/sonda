//! Keeps the computer from sleeping while a recording runs.

use std::process::{Child, Command};
use std::time::Duration;

/// macOS's own tool for holding off sleep. Named by full path, so nothing else on the
/// search path can stand in for it.
const CAFFEINATE: &str = "/usr/bin/caffeinate";
const SETTLE: Duration = Duration::from_millis(50);

/// Holds sleep off for as long as it lives. On systems other than macOS it does
/// nothing, and `is_on` says so. A closed lid still puts a laptop to sleep.
pub struct Awake(Option<Child>);

impl Awake {
    pub fn start() -> Awake {
        if !cfg!(target_os = "macos") {
            return Awake(None);
        }
        // `-w` ends the helper with this process, should the guard never be dropped
        let pid = std::process::id().to_string();
        let child = Command::new(CAFFEINATE)
            .args(["-dimsu", "-w", &pid])
            .spawn();
        let mut awake = Awake(child.ok());
        // a helper that cannot do its job ends at once; give it a moment to show that
        std::thread::sleep(SETTLE);
        awake.is_on();
        awake
    }

    /// Whether sleep is being held off right now. A helper that has ended counts as off.
    pub fn is_on(&mut self) -> bool {
        let ended = match self.0.as_mut() {
            Some(child) => !matches!(child.try_wait(), Ok(None)),
            None => return false,
        };
        if ended {
            self.0 = None;
        }
        !ended
    }

    /// Lets the computer sleep again.
    pub fn end(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alive(pid: u32) -> bool {
        let mut probe = Command::new("/bin/kill");
        probe.args(["-0", &pid.to_string()]);
        probe.status().unwrap().success()
    }

    #[test]
    fn sleep_is_held_off_on_a_mac_until_the_guard_ends() {
        let mut awake = Awake::start();
        assert_eq!(awake.is_on(), cfg!(target_os = "macos"));
        let helper = awake.0.as_ref().map(Child::id);
        awake.end();
        assert!(!awake.is_on());
        assert!(!helper.is_some_and(alive), "the helper outlived the guard");
    }

    #[test]
    fn a_helper_that_ended_by_itself_counts_as_off() {
        let mut awake = Awake::start();
        let Some(pid) = awake.0.as_ref().map(Child::id) else {
            return;
        };
        let killed = Command::new("/bin/kill").arg(pid.to_string()).status();
        assert!(killed.unwrap().success());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!awake.is_on());
    }
}
