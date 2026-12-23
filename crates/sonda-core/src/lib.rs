//! Sonda core: read-only diagnostics for BMW F/G-series cars over an ENET cable.
//!
//! This crate has no user interface and opens no network connection except to the
//! car on the local link. Every request passes the allowlist in [`safety`].

pub mod analysis;
pub mod cars;
pub mod clock;
pub mod codes;
pub mod discovery;
pub mod doip;
pub mod drive;
pub mod drops;
pub mod elm;
pub mod error;
pub mod faults;
pub mod files;
pub mod hsfz;
pub mod i18n;
pub mod net;
pub mod pids;
pub mod power;
pub mod progress;
pub mod pulls;
pub mod record;
pub mod safety;
pub mod serial;
pub mod session;
pub mod sim;
pub mod sweep;
pub mod timers;
pub mod transport;
pub mod uds;
pub mod versions;
pub mod wheel;

pub use error::{Error, Result};
pub use transport::Car;
