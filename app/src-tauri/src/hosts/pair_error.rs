//! The error the host commands return to the webview: a stable code, a short
//! message a user can act on, and the retry delay when the host gave one.

use serde::Serialize;
use skein_client::PairError;

use super::keychain::KeychainError;
use super::model::{AddressError, PortError};
use super::store::StoreError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HostErrorCode {
    InvalidAddress,
    InvalidPort,
    InvalidPairingString,
    NoKeychain,
    KeychainFailed,
    KeyMismatch,
    PairingRefused,
    InvalidName,
    RateLimited,
    Unreachable,
    Timeout,
    Interrupted,
    ServerError,
    Protocol,
    IsLocal,
    UnknownHost,
    StoreFailed,
    NotConnected,
    LocalUnavailable,
    LinkFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostError {
    pub(crate) code: HostErrorCode,
    pub(crate) message: String,
    pub(crate) retry_after_secs: Option<u64>,
}

impl HostError {
    pub(crate) fn new(code: HostErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retry_after_secs: None,
        }
    }

    pub(crate) fn invalid_address(e: AddressError) -> Self {
        Self::new(HostErrorCode::InvalidAddress, e.to_string())
    }

    pub(crate) fn invalid_port(e: PortError) -> Self {
        Self::new(HostErrorCode::InvalidPort, e.to_string())
    }

    pub(crate) fn invalid_pairing_string() -> Self {
        Self::new(
            HostErrorCode::InvalidPairingString,
            "that is not a pairing string; paste the whole line `skeind pair` printed, \
             it starts with skeinpair1.",
        )
    }

    /// The pairing reached this computer's own daemon, which created a device
    /// for it. `device_id` is not a secret; the token is never named.
    pub(crate) fn is_local(device_id: &str) -> Self {
        Self::new(
            HostErrorCode::IsLocal,
            format!(
                "that host is this computer's own Skein daemon; it needs no pairing. The \
                 pairing created the device {device_id} on it, remove it with \
                 `skeind devices revoke {device_id}`"
            ),
        )
    }

    pub(crate) fn unknown_host(daemon_id: &str) -> Self {
        Self::new(
            HostErrorCode::UnknownHost,
            format!("no paired host has the id {daemon_id}"),
        )
    }

    pub(crate) fn not_connected() -> Self {
        Self::new(
            HostErrorCode::NotConnected,
            "the host is not connected; linking needs a connected host",
        )
    }

    pub(crate) fn local_unavailable() -> Self {
        Self::new(
            HostErrorCode::LocalUnavailable,
            "this computer's Skein daemon has not answered yet; try again once it runs",
        )
    }

    /// `what` failed with a daemon's `error`. Only a refusal code is quoted:
    /// other text is not ours to show.
    pub(crate) fn link_failed(what: &str, error: &str) -> Self {
        let code = error.len() <= 32 && error.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        let message = if code && !error.is_empty() {
            format!("{what} ({error})")
        } else {
            what.to_owned()
        };
        Self::new(HostErrorCode::LinkFailed, message)
    }
}

/// Exhaustive on purpose: a new `PairError` variant must be given a code here.
pub(crate) fn from_pair_error(e: &PairError) -> HostError {
    use HostErrorCode as C;
    match e {
        PairError::InvalidEndpoint(_) => HostError::new(
            C::InvalidAddress,
            "the address or the key in the pairing string cannot be used",
        ),
        PairError::Io(_) => HostError::new(
            C::Unreachable,
            "could not reach the host; check the address and port, and that skeind is \
             listening there",
        ),
        PairError::KeyMismatch => HostError::new(
            C::KeyMismatch,
            "the host's key is not the one in the pairing string; the code was not sent. \
             Check the address, and that the pairing string comes from that host",
        ),
        PairError::Tls(_) => HostError::new(
            C::Unreachable,
            "the secure connection to the host could not be set up; the code was not sent",
        ),
        PairError::Refused => HostError::new(
            C::PairingRefused,
            "the host refused the code; codes are single-use and expire after 5 minutes. \
             Run `skeind pair` on the host again",
        ),
        PairError::InvalidName => HostError::new(
            C::InvalidName,
            "the host does not accept this device name; the code is still valid, try another name",
        ),
        PairError::BadRequest => HostError::new(
            C::Protocol,
            "the host rejected the pairing request as malformed; this is a bug in Skein",
        ),
        PairError::RateLimited { retry_after } => HostError {
            code: C::RateLimited,
            message: match retry_after {
                Some(d) => format!(
                    "the host is rate limiting this address; try again in {} s",
                    d.as_secs()
                ),
                None => "the host is rate limiting this address; try again later".to_string(),
            },
            retry_after_secs: retry_after.map(|d| d.as_secs()),
        },
        PairError::Server(status) => HostError::new(
            C::ServerError,
            format!("the host answered the pairing with HTTP {status}"),
        ),
        PairError::Interrupted => HostError::new(
            C::Interrupted,
            "the connection dropped after the code was sent, so the device may have been \
             created on the host; run `skeind devices` there and revoke it before pairing again",
        ),
        PairError::Timeout => HostError::new(
            C::Timeout,
            "the host did not answer in time; nothing was paired",
        ),
        PairError::Protocol(_) => HostError::new(
            C::Protocol,
            "the host's answer was not understood, so the device may have been created on \
             it; run `skeind devices` there and revoke it before pairing again",
        ),
    }
}

impl From<&PairError> for HostError {
    fn from(e: &PairError) -> Self {
        from_pair_error(e)
    }
}

impl From<KeychainError> for HostError {
    fn from(e: KeychainError) -> Self {
        match e {
            KeychainError::Unavailable(_) => Self::new(
                HostErrorCode::NoKeychain,
                "no OS keychain or secret service is available (or it is locked); Skein will \
                 not store the token in a file. Unlock or install one and try again",
            ),
            KeychainError::Failed(_) => Self::new(
                HostErrorCode::KeychainFailed,
                "the OS keychain could not store or read the token",
            ),
        }
    }
}

impl From<StoreError> for HostError {
    fn from(e: StoreError) -> Self {
        Self::new(HostErrorCode::StoreFailed, e.to_string())
    }
}
