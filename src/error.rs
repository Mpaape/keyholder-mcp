//! One error type for the whole crate: a kind, so callers can tell a policy
//! refusal from a vault failure, and a message that never carries a value.

use std::fmt;

/// What went wrong, independent of the wording.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A malformed reference.
    Invalid,
    /// The command is not in the allow list.
    NotAllowed,
    /// A `vault://` reference outside the project scope.
    OutOfScope,
    /// A `bao://` path that is not listed in `KEYHOLDER_DYNAMIC`.
    DynamicNotAllowed,
    /// HTTP 403: the token expired or was revoked, or the policy refuses.
    Denied,
    /// The secret or the field does not exist.
    NotFound,
    /// The vault answered but is sealed.
    Sealed,
    /// Anything else.
    Other,
}

/// An error with a kind. `context` adds a prefix and keeps the kind, so a
/// wrapped refusal is still recognizable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: Kind,
    msg: String,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(kind: Kind, msg: impl Into<String>) -> Self {
        Self {
            kind,
            msg: msg.into(),
        }
    }

    pub fn other(msg: impl Into<String>) -> Self {
        Self::new(Kind::Other, msg)
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn is(&self, kind: Kind) -> bool {
        self.kind == kind
    }

    /// `"<prefix>: <message>"`, same kind.
    pub fn context(self, prefix: impl fmt::Display) -> Self {
        Self {
            kind: self.kind,
            msg: format!("{prefix}: {}", self.msg),
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {}
