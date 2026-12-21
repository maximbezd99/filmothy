//! What can go wrong, for every layer: what kind of failure it is and what to
//! tell the user. The ways in decide what each kind means to them (an HTTP
//! status, an MCP error).

use std::{fmt, io};

/// The kinds of failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// What was asked for doesn't make sense (a name too long, a page that isn't there…).
    Invalid,
    NotFound,
    /// It needs an open board, and none is.
    NoBoard,
    /// The bytes given can't be used (not an image, a damaged board index).
    Unreadable,
    Forbidden,
    /// It needs an OpenRouter key first.
    NeedsKey,
    /// It was changed by someone else meanwhile (read it again).
    Conflict,
    /// OpenRouter, or a site something was downloaded from, failed.
    Upstream,
    Internal,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Error {
    pub kind: Kind,
    /// Said to the user as it is.
    pub msg: String,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn new(kind: Kind, msg: impl Into<String>) -> Error {
        Error { kind, msg: msg.into() }
    }

    pub fn invalid(msg: impl Into<String>) -> Error {
        Error::new(Kind::Invalid, msg)
    }

    pub fn not_found(msg: impl Into<String>) -> Error {
        Error::new(Kind::NotFound, msg)
    }

    pub fn upstream(msg: impl Into<String>) -> Error {
        Error::new(Kind::Upstream, msg)
    }

    pub fn internal(msg: impl Into<String>) -> Error {
        Error::new(Kind::Internal, msg)
    }

    pub fn no_board() -> Error {
        Error::new(Kind::NoBoard, "no board is open — open or create one first")
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        let kind = match e.kind() {
            io::ErrorKind::NotFound => Kind::NotFound,
            io::ErrorKind::InvalidData => Kind::Unreadable,
            io::ErrorKind::InvalidInput | io::ErrorKind::AlreadyExists => Kind::Invalid,
            io::ErrorKind::PermissionDenied => Kind::Forbidden,
            _ => Kind::Internal,
        };
        Error::new(kind, e.to_string())
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Error {
        Error::internal(e.to_string())
    }
}
