use std::fmt;

/// Everything that can go wrong when talking to the car.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The request is not on the read-only allowlist. Nothing was sent.
    Forbidden(String),
    /// The connection to the car failed or broke.
    Link(String),
    /// The module did not answer in time. The connection itself may be fine.
    NoResponse(String),
    /// Writing a local file failed.
    Io(String),
    /// The module answered with a UDS negative response.
    Negative { sid: u8, nrc: u8 },
    /// The user stopped a read before it finished. Nothing is wrong with the car.
    Stopped,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Short name of a UDS negative response code.
pub fn nrc_name(nrc: u8) -> &'static str {
    match nrc {
        0x10 => "general reject",
        0x11 => "service not supported",
        0x12 => "sub-function not supported",
        0x13 => "incorrect message length or format",
        0x14 => "response too long",
        0x21 => "busy, repeat request",
        0x22 => "conditions not correct",
        0x24 => "request sequence error",
        0x31 => "request out of range",
        0x33 => "security access denied",
        0x78 => "response pending",
        0x7E => "sub-function not supported in active session",
        0x7F => "service not supported in active session",
        _ => "unknown",
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Forbidden(m) => write!(f, "blocked by the read-only allowlist: {m}"),
            Error::Link(m) => write!(f, "connection problem: {m}"),
            Error::NoResponse(m) => write!(f, "no response: {m}"),
            Error::Io(m) => write!(f, "{m}"),
            Error::Stopped => write!(f, "stopped"),
            Error::Negative { sid, nrc } => {
                write!(
                    f,
                    "service 0x{sid:02X} refused: NRC 0x{nrc:02X} ({})",
                    nrc_name(*nrc)
                )
            }
        }
    }
}

impl std::error::Error for Error {}
