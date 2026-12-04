use std::fmt;
use std::io;

/// Why [`crate::Client::connect`] failed.
#[derive(Debug)]
pub enum ConnectError {
    /// Nothing is listening at the endpoint (no pipe, no socket, or the
    /// socket file is stale). The cutover (#800) starts the daemon on this.
    NotRunning,
    /// Any other IO failure.
    Io(io::Error),
    /// The pipe exists but is not owned by the current user; no request
    /// was sent.
    NotOwner,
    /// The two sides speak different protocol versions.
    VersionMismatch {
        client: u32,
        daemon: u32,
        message: String,
    },
    /// The daemon broke the protocol during the handshake, or the endpoint
    /// is not of this OS's kind.
    Protocol(String),
    /// The daemon did not answer the hello in time.
    Timeout,
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotRunning => f.write_str("skeind is not running"),
            Self::Io(e) => write!(f, "cannot connect to skeind: {e}"),
            Self::NotOwner => {
                f.write_str("the skeind pipe is not owned by the current user; refusing to use it")
            }
            Self::VersionMismatch {
                client,
                daemon,
                message,
            } => write!(
                f,
                "protocol version mismatch (client {client}, daemon {daemon}): {message}"
            ),
            Self::Protocol(m) => write!(f, "skeind protocol error: {m}"),
            Self::Timeout => f.write_str("skeind did not answer the hello in time"),
        }
    }
}

impl std::error::Error for ConnectError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for ConnectError {
    /// "Nothing is listening" is told apart from other IO errors.
    fn from(e: io::Error) -> Self {
        match e.kind() {
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => Self::NotRunning,
            _ => Self::Io(e),
        }
    }
}
