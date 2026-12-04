use std::fmt;

use super::frame::FrameKind;

/// A protocol violation. The reader of a connection that sees one closes it.
#[derive(Debug)]
pub enum WireError {
    /// A header carried a kind byte this version does not define.
    UnknownKind(u8),
    /// A header announced more payload than the limit for its kind.
    FrameTooLong {
        kind: FrameKind,
        len: u32,
        limit: u32,
    },
    /// A payload was not the JSON it should be.
    BadJson(serde_json::Error),
    /// A frame of this kind is not a response.
    WrongKind(FrameKind),
    /// A raw-bytes stream item that should have been UTF-8 text was not.
    BadUtf8,
    /// A raw-bytes stream item arrived on a stream whose items are JSON.
    UnexpectedBytes,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownKind(k) => write!(f, "unknown frame kind 0x{k:02x}"),
            Self::FrameTooLong { kind, len, limit } => {
                write!(
                    f,
                    "{kind:?} frame of {len} bytes exceeds the limit of {limit}"
                )
            }
            Self::BadJson(e) => write!(f, "bad JSON in frame payload: {e}"),
            Self::WrongKind(kind) => write!(f, "{kind:?} frame is not the kind expected here"),
            Self::BadUtf8 => write!(f, "stream item bytes are not valid UTF-8"),
            Self::UnexpectedBytes => write!(f, "raw bytes on a stream of JSON items"),
        }
    }
}

impl std::error::Error for WireError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::BadJson(e) => Some(e),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for WireError {
    fn from(e: serde_json::Error) -> Self {
        Self::BadJson(e)
    }
}
