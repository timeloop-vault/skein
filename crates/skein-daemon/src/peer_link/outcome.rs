//! What follows a connect that failed or a connection that ended. Pure.
//! Every reason here is our own word: nothing the other side said reaches a
//! state, an event or a log.

use std::time::Duration;

use skein_client::{CloseReason, ConnectError};

/// How long to wait between attempts; tests shorten it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timings {
    /// Waits after a failed attempt or a lost connection; the last repeats.
    pub backoff: Vec<Duration>,
    /// The wait while the other daemon speaks another protocol version.
    pub incompatible_retry: Duration,
    /// A connection that stayed live this long restarts `backoff`.
    pub stable_after: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            backoff: [1, 2, 5, 10, 30].map(Duration::from_secs).to_vec(),
            incompatible_retry: Duration::from_secs(30),
            stable_after: Duration::from_secs(30),
        }
    }
}

/// What the dialer does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Next {
    /// Terminal until the user links again.
    Refused(&'static str),
    /// Retried slowly: the other side may be updated.
    Incompatible,
    /// Retried with backoff, never sooner than `floor`.
    Offline { floor: Option<Duration> },
}

const OFFLINE: Next = Next::Offline { floor: None };

pub(super) fn after_connect_error(error: &ConnectError) -> Next {
    match error {
        ConnectError::Unauthorized => Next::Refused("unauthorized"),
        ConnectError::Closed(reason) => after_close(Some(*reason)),
        ConnectError::KeyMismatch => Next::Refused("key_mismatch"),
        ConnectError::InvalidEndpoint(_) => Next::Refused("bad_endpoint"),
        ConnectError::TlsSetup(_) => Next::Refused("tls_setup"),
        // The code is the other side's text: only map it onto our own words.
        ConnectError::Refused { code } => Next::Refused(match code.as_str() {
            "self_link" => "self_link",
            "wrong_daemon" => "wrong_daemon",
            "peer_scope" => "peer_scope",
            _ => "refused",
        }),
        ConnectError::VersionMismatch { .. } => Next::Incompatible,
        ConnectError::RateLimited { retry_after } => Next::Offline {
            floor: Some(*retry_after),
        },
        ConnectError::NotRunning
        | ConnectError::Io(_)
        | ConnectError::NotOwner
        | ConnectError::Protocol(_)
        | ConnectError::Timeout
        | ConnectError::Tls(_)
        | ConnectError::DeviceLimit
        | ConnectError::Http(_) => OFFLINE,
    }
}

/// `reason` is [`skein_client::Client::close_reason`] of a lost connection.
pub(super) fn after_close(reason: Option<CloseReason>) -> Next {
    match reason {
        Some(CloseReason::Revoked) => Next::Refused("revoked"),
        Some(CloseReason::Expired) => Next::Refused("expired"),
        // Terminal on purpose. A dialer holds one connection at a time, so
        // being replaced means something else uses this credential (a copied
        // data folder or a stolen peer file). Retrying would make the two
        // replace each other for ever.
        Some(CloseReason::Replaced) => Next::Refused("replaced"),
        None => OFFLINE,
    }
}

/// Why a daemon that answered as `answered` must not be used, if it must not.
pub(super) fn wrong_identity(own: &str, linked: &str, answered: &str) -> Option<&'static str> {
    if answered == own {
        Some("self_link")
    } else if answered != linked {
        Some("wrong_daemon")
    } else {
        None
    }
}

/// Where one link's task is in the backoff table.
#[derive(Debug, Default)]
pub(super) struct Backoff {
    failures: usize,
}

impl Backoff {
    /// The wait before the next attempt. `lived` is how long the connection
    /// that just ended was live, `None` when there was none.
    pub(super) fn wait(
        &mut self,
        timings: &Timings,
        lived: Option<Duration>,
        floor: Option<Duration>,
    ) -> Duration {
        if lived.is_some_and(|l| l >= timings.stable_after) {
            self.failures = 0;
        }
        let base = timings
            .backoff
            .get(self.failures)
            .or(timings.backoff.last())
            .copied()
            .unwrap_or(Duration::from_secs(30));
        self.failures = self.failures.saturating_add(1);
        floor.map_or(base, |f| base.max(f))
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn every_connect_error_has_its_outcome() {
        let refused = |code: &str| ConnectError::Refused { code: code.into() };
        let table = [
            (ConnectError::Unauthorized, Next::Refused("unauthorized")),
            (
                ConnectError::Closed(CloseReason::Revoked),
                Next::Refused("revoked"),
            ),
            (
                ConnectError::Closed(CloseReason::Expired),
                Next::Refused("expired"),
            ),
            (
                ConnectError::Closed(CloseReason::Replaced),
                Next::Refused("replaced"),
            ),
            (ConnectError::KeyMismatch, Next::Refused("key_mismatch")),
            (
                ConnectError::InvalidEndpoint("x".into()),
                Next::Refused("bad_endpoint"),
            ),
            (
                ConnectError::TlsSetup("x".into()),
                Next::Refused("tls_setup"),
            ),
            (refused("self_link"), Next::Refused("self_link")),
            (refused("wrong_daemon"), Next::Refused("wrong_daemon")),
            (refused("peer_scope"), Next::Refused("peer_scope")),
            (refused("<peer text>"), Next::Refused("refused")),
            (
                ConnectError::VersionMismatch {
                    client: 17,
                    daemon: 18,
                    message: "x".into(),
                },
                Next::Incompatible,
            ),
            (ConnectError::NotRunning, OFFLINE),
            (ConnectError::Io(io::Error::other("x")), OFFLINE),
            (ConnectError::Timeout, OFFLINE),
            (ConnectError::Protocol("x".into()), OFFLINE),
            (ConnectError::Tls("x".into()), OFFLINE),
            (ConnectError::Http(500), OFFLINE),
            (ConnectError::NotOwner, OFFLINE),
            (ConnectError::DeviceLimit, OFFLINE),
            (
                ConnectError::RateLimited {
                    retry_after: Duration::from_secs(7),
                },
                Next::Offline {
                    floor: Some(Duration::from_secs(7)),
                },
            ),
        ];
        for (error, next) in table {
            assert_eq!(after_connect_error(&error), next, "{error:?}");
        }
        assert_eq!(after_close(None), OFFLINE);
    }

    #[test]
    fn identity() {
        assert_eq!(wrong_identity("own", "b", "b"), None);
        assert_eq!(wrong_identity("own", "b", "c"), Some("wrong_daemon"));
        assert_eq!(wrong_identity("own", "b", ""), Some("wrong_daemon"));
        assert_eq!(wrong_identity("own", "b", "own"), Some("self_link"));
    }

    #[test]
    fn backoff_table_floor_and_restart() {
        let t = Timings::default();
        let secs = Duration::from_secs;
        let mut b = Backoff::default();
        let waits: Vec<_> = (0..7).map(|_| b.wait(&t, None, None)).collect();
        assert_eq!(waits, [1, 2, 5, 10, 30, 30, 30].map(secs));
        // A connection that dropped at once keeps backing off.
        assert_eq!(b.wait(&t, Some(secs(29)), None), secs(30));
        // A stable one restarts the table.
        assert_eq!(b.wait(&t, Some(secs(30)), None), secs(1));
        assert_eq!(b.wait(&t, None, Some(secs(60))), secs(60));
        assert_eq!(b.wait(&t, None, Some(secs(1))), secs(5));
    }
}
