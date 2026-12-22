//! Shared by the tests of this crate.

use std::path::PathBuf;

/// A fresh folder per test, removed when the guard drops.
pub struct Out(pub PathBuf);

impl Out {
    pub fn new(name: &str) -> Out {
        let id = std::process::id();
        Out(std::env::temp_dir().join(format!("sonda-app-test-{id}-{name}")))
    }

    /// The same, with the folder already made.
    pub fn made(name: &str) -> Out {
        let out = Out::new(name);
        std::fs::create_dir_all(&out.0).unwrap();
        out
    }
}

impl Drop for Out {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
