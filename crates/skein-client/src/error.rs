use std::fmt;
use std::io;
use std::time::Duration;

use crate::ws_stream::CloseReason;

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
    /// The daemon speaks this protocol version and refused the hello all the
    /// same. `code` is text from the other side; the known codes are
    /// `self_link` (a daemon dialled itself), `wrong_daemon` (the hello named
    /// another daemon than the one that answered) and `peer_scope` (the
    /// credential may not do what was asked). Its message is not carried.
    Refused { code: String },
    /// The daemon broke the protocol during the handshake, or the endpoint
    /// is not of this OS's kind.
    Protocol(String),
    /// The daemon did not answer in time: the hello, or (remote) the TCP, TLS
    /// and upgrade steps within their 10 s limit.
    Timeout,
    /// The remote host closed the connection on purpose before the hello was
    /// answered. `Revoked` and `Expired`: stop, do not reconnect with the same
    /// token. `Replaced`: a newer connection with the same credential took
    /// over.
    Closed(CloseReason),
    /// The remote endpoint's address or key hash is unusable. The message
    /// never contains the token.
    InvalidEndpoint(String),
    /// The remote host presented a key other than the paired one. Never
    /// retried automatically.
    KeyMismatch,
    /// The TLS handshake with the remote host failed for another reason.
    Tls(String),
    /// The TLS client could not be set up, before any network I/O. Retrying
    /// cannot help.
    TlsSetup(String),
    /// The remote host refused the token (unknown, revoked or expired): stop,
    /// do not reconnect.
    Unauthorized,
    /// The remote host locked this address out; wait `retry_after`.
    RateLimited { retry_after: Duration },
    /// This device already holds its maximum number of connections.
    DeviceLimit,
    /// The upgrade was answered with any other status.
    Http(u16),
}

/// Maps a refused WebSocket upgrade to its error: the status and the
/// `Retry-After` header value, if any.
pub(crate) fn status_error(status: u16, retry_after: Option<&str>) -> ConnectError {
    match status {
        401 => ConnectError::Unauthorized,
        429 => match retry_after.and_then(|v| v.trim().parse::<u64>().ok()) {
            Some(secs) => ConnectError::RateLimited {
                retry_after: Duration::from_secs(secs),
            },
            None => ConnectError::DeviceLimit,
        },
        other => ConnectError::Http(other),
    }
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
            Self::Refused { code } => {
                write!(f, "skeind refused the connection (code {code:?})")
            }
            Self::Protocol(m) => write!(f, "skeind protocol error: {m}"),
            Self::Timeout => f.write_str("skeind did not answer in time"),
            Self::Closed(CloseReason::Revoked) => {
                f.write_str("the host closed the connection: the device was revoked")
            }
            Self::Closed(CloseReason::Expired) => {
                f.write_str("the host closed the connection: the device's access expired")
            }
            Self::Closed(CloseReason::Replaced) => f.write_str(
                "the host closed the connection: a newer connection with the same credential took over",
            ),
            Self::InvalidEndpoint(m) => write!(f, "invalid remote skeind endpoint: {m}"),
            Self::KeyMismatch => f.write_str(
                "the remote host presents a different key than the paired one; refusing to connect",
            ),
            Self::Tls(m) => write!(f, "TLS handshake with the remote skeind failed: {m}"),
            Self::TlsSetup(m) => {
                write!(f, "TLS for the remote skeind could not be set up: {m}")
            }
            Self::Unauthorized => f.write_str(
                "the remote skeind does not accept this device token (unknown, revoked or expired)",
            ),
            Self::RateLimited { retry_after } => write!(
                f,
                "the remote skeind is rate limiting this address; retry in {} s",
                retry_after.as_secs()
            ),
            Self::DeviceLimit => f.write_str(
                "this device already holds its maximum number of connections to the remote skeind",
            ),
            Self::Http(status) => write!(
                f,
                "the remote skeind answered the upgrade with HTTP {status}"
            ),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_mapping() {
        assert!(matches!(
            status_error(401, None),
            ConnectError::Unauthorized
        ));
        assert!(matches!(
            status_error(429, Some("7")),
            ConnectError::RateLimited { retry_after } if retry_after == Duration::from_secs(7)
        ));
        assert!(matches!(status_error(429, None), ConnectError::DeviceLimit));
        assert!(matches!(
            status_error(429, Some("soon")),
            ConnectError::DeviceLimit
        ));
        assert!(matches!(
            status_error(429, Some("-3")),
            ConnectError::DeviceLimit
        ));
        assert!(matches!(status_error(403, None), ConnectError::Http(403)));
        assert!(matches!(
            status_error(500, Some("7")),
            ConnectError::Http(500)
        ));
    }
}
