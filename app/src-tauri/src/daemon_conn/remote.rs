//! What is different about a remote daemon's supervisor (#987): how a failed
//! connect or a close is read, how long it waits between attempts, and how it
//! is shut down for good when the host is removed.
//!
//! Offline is the only state a remote retries by itself, and a daemon that
//! announced its own stop counts as offline (#1028): nothing says whether it
//! will come back. A refusal (the host
//! said no, or is not the host it was paired with) is terminal until the user
//! acts, because retrying it only repeats the refusal (and a 401 repeated is a
//! lockout). No message here ever contains the device token or a pairing code:
//! only the endpoint's own `Debug` would name it, and it redacts it.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use skein_client::{CallReceiver, CloseReason, ConnectError};
use skein_proto::wire::{ClientKind, Endpoint, Hello, RemoteEndpoint};

use super::state::{MismatchKind, RefusedReason};
use super::{Config, DaemonKind, DaemonState, Supervisor, Timings};

/// What the user is told when the host is removed from under a supervisor.
pub(super) const REMOVED: &str = "This host was removed.";

/// What a remote supervisor says when nothing answers at its endpoint: it
/// never starts the daemon, so it only waits for it.
fn not_reachable(daemon_id: &str) -> String {
    format!("the remote Skein daemon {daemon_id} is not reachable")
}

fn refused(reason: RefusedReason, message: &str) -> DaemonState {
    DaemonState::Refused {
        reason,
        message: message.to_owned(),
    }
}

/// The state a failed connect to a REMOTE daemon leaves the app in, and the
/// least time the next attempt must wait (only a rate limit names one).
///
/// Exhaustive on purpose: a new [`ConnectError`] must be placed here.
pub(super) fn classify_remote(
    error: &ConnectError,
    daemon_id: &str,
) -> (DaemonState, Option<Duration>) {
    let state = match error {
        ConnectError::Unauthorized => refused(
            RefusedReason::Unauthorized,
            "The host no longer accepts this device. Pair it again.",
        ),
        ConnectError::KeyMismatch => refused(
            RefusedReason::KeyMismatch,
            "The host presents a different key than the one it was paired with. Refusing to connect.",
        ),
        ConnectError::DeviceLimit => refused(
            RefusedReason::DeviceLimit,
            "This device already holds the maximum number of connections to the host.",
        ),
        ConnectError::Closed(reason) => after_close(*reason),
        // Codes meant for a dialling daemon; this app connects as a device.
        // The code is the host's own text, so it is not shown.
        ConnectError::Refused { .. } => refused(
            RefusedReason::Unauthorized,
            "The host refused this connection.",
        ),
        ConnectError::VersionMismatch { client, daemon, .. } => DaemonState::Mismatch {
            kind: MismatchKind::Protocol,
            daemon: daemon.to_string(),
            app: client.to_string(),
        },
        ConnectError::RateLimited { retry_after } => {
            return (
                DaemonState::Failed {
                    message: error.to_string(),
                },
                Some(*retry_after),
            );
        }
        // The client's own detail is left out: it never names key material,
        // but the user's next step is the same whatever it was.
        ConnectError::InvalidEndpoint(_) => refused(
            RefusedReason::BadEndpoint,
            "This host's stored address or key is not usable. Remove the host and pair it again.",
        ),
        ConnectError::TlsSetup(detail) => {
            // A rustls configuration error: it names no token or key.
            tracing::warn!("TLS setup for a remote daemon failed: {detail}");
            refused(
                RefusedReason::TlsSetup,
                "This app could not set up a secure connection. Restart or update Skein, then retry.",
            )
        }
        ConnectError::NotRunning => DaemonState::Failed {
            message: not_reachable(daemon_id),
        },
        ConnectError::Io(_)
        | ConnectError::NotOwner
        | ConnectError::Protocol(_)
        | ConnectError::Timeout
        | ConnectError::Tls(_)
        | ConnectError::Http(_) => DaemonState::Failed {
            message: error.to_string(),
        },
    };
    (state, None)
}

/// The state of a remote connection the host closed on purpose. `Replaced` is
/// `failed`, which is retried; the others are terminal.
pub(super) fn after_close(reason: CloseReason) -> DaemonState {
    match reason {
        CloseReason::Revoked => refused(RefusedReason::Revoked, "The host revoked this device."),
        CloseReason::Expired => refused(
            RefusedReason::Expired,
            "This device's access to the host expired.",
        ),
        CloseReason::Replaced => DaemonState::Failed {
            message: "The host replaced this connection with a newer one.".to_owned(),
        },
    }
}

/// A host that answered as another daemon than the configured one.
pub(super) fn wrong_daemon(configured: &str, answered: &str) -> DaemonState {
    refused(
        RefusedReason::WrongDaemon,
        &format!("The host answered as {answered}, but this one is configured as {configured}."),
    )
}

/// What a remote daemon's call is answered with.
const CALLS_REFUSED: &str = "this app does not answer a remote host's calls";

/// How a remote supervisor reads the local daemon's id.
pub(super) type LocalIdSource = Arc<dyn Fn() -> Option<String> + Send + Sync>;

/// What the local daemon's adopt calls with the daemon's id.
pub(super) type IdentifiedHook = Arc<dyn Fn(&str) + Send + Sync>;

/// The hello to a remote daemon: no capabilities, so skeind never routes a
/// design, capture or unsaved-files call to this app. (The design tunnel,
/// #992, is app-to-daemon requests only (`design.fetch`), so it needs no
/// capability; a remote daemon is still served no client calls.)
pub(super) fn remote_hello() -> Hello {
    Hello::new(ClientKind::App, vec![])
}

/// Answers every call a remote daemon makes with a refusal, for as long as
/// its connection lasts. Defence behind [`remote_hello`]: the capabilities
/// are the daemon's to honour, this is the app's own refusal.
pub(super) async fn refuse_calls(mut receiver: CallReceiver) {
    while let Some(call) = receiver.recv().await {
        call.reply(Err(CALLS_REFUSED.to_owned()));
    }
}

/// An address that is this computer's own daemon, paired as if it were a host.
pub(super) fn local_collision() -> DaemonState {
    refused(
        RefusedReason::WrongDaemon,
        "This address is this computer's own Skein daemon, not a remote host. Remove this host.",
    )
}

/// How long to wait after the `failures`-th failure (0-based): the table's
/// entry, the last one repeating, but never less than the `floor` a host asked
/// for.
pub(super) fn wait_after(table: &[Duration], failures: usize, floor: Option<Duration>) -> Duration {
    let base = table
        .get(failures)
        .or(table.last())
        .copied()
        .unwrap_or_default();
    floor.map_or(base, |f| base.max(f))
}

impl Config {
    /// The configuration of a remote daemon `daemon_id` at `endpoint`.
    pub(crate) fn remote(daemon_id: String, endpoint: RemoteEndpoint, app_build: String) -> Self {
        Self {
            kind: DaemonKind::Remote { daemon_id },
            endpoint: Endpoint::Remote(endpoint),
            app_build,
            timings: Timings::default(),
        }
    }
}

impl Supervisor {
    /// Remote: tells it how to read the local daemon's id.
    pub(super) fn set_local_id_source(&self, source: LocalIdSource) {
        *self.0.local_id.lock() = Some(source);
    }

    /// Local: calls `hook` with the daemon's id each time a connection is
    /// adopted, before `connected` is stored.
    pub(super) fn set_identified_hook(&self, hook: IdentifiedHook) {
        *self.0.identified.lock() = Some(hook);
    }

    /// Whether `daemon_id` is the local daemon's, as far as is known yet.
    pub(super) fn is_local_daemon(&self, daemon_id: &str) -> bool {
        let source = self.0.local_id.lock().clone();
        source.and_then(|read| read()).as_deref() == Some(daemon_id)
    }

    /// Drops the connection of a remote found to be the local daemon.
    pub(super) fn enforce_collision(&self) {
        if self.0.collided.load(Ordering::SeqCst) {
            self.0.link.set(None);
            *self.0.client.lock() = None;
        }
    }

    /// A remote found to be the local daemon (its id became known after this
    /// one connected): refused for good, connection closed, retries ended.
    /// No-op when removed.
    pub(super) fn refuse_collision(&self) {
        let inner = &self.0;
        {
            let mut slot = inner.state.lock();
            if inner.removed.load(Ordering::SeqCst) {
                return;
            }
            inner.collided.store(true, Ordering::SeqCst);
            inner.epoch.fetch_add(1, Ordering::SeqCst);
            let state = local_collision();
            slot.clone_from(&state);
            (inner.seams.emit)(&self.event_for(state));
        }
        self.enforce_collision();
    }

    /// Connects a remote daemon and keeps trying while it is offline: one
    /// attempt is awaited and its state returned; when that is `failed` the
    /// retries (backoff 1 to 30 s, a rate limit's `Retry-After` as the floor)
    /// go on on a task of their own until the daemon connects, is refused or
    /// mismatched, the host is removed, or an explicit retry takes over.
    ///
    /// Also the explicit retry: [`Supervisor::start`] calls it for a remote
    /// from `failed`, `mismatch`, `refused` and `stopped`; in any other state
    /// it changes nothing.
    pub(crate) async fn connect_remote(&self) -> DaemonState {
        let state = self.attempt(super::supervisor::Entry::Start).await;
        if matches!(state, DaemonState::Failed { .. })
            && !self.0.kind.is_local()
            && !self.0.removed.load(Ordering::SeqCst)
        {
            let epoch = self.0.epoch.load(Ordering::SeqCst);
            let this = self.clone();
            self.0.runtime.spawn(async move {
                this.retry_loop(epoch, true).await;
            });
        }
        state
    }

    /// Ends this supervisor for good (the host was removed or replaced): the
    /// final state is `stopped` with [`REMOVED`] and nothing is emitted after
    /// it. The epoch is bumped, so a retry loop sleeping on it ends; the link
    /// and the connection handle are dropped, so the socket closes (its event
    /// subscription, call stream and page streams end the way they do on any
    /// link loss); an attempt that is mid-connect never adopts and never
    /// emits (`removed` is checked under the state lock and before the link
    /// is installed). Returns false when it was already shut down.
    pub(super) fn shut_down(&self) -> bool {
        let inner = &self.0;
        {
            let mut slot = inner.state.lock();
            if inner.removed.swap(true, Ordering::SeqCst) {
                return false;
            }
            inner.epoch.fetch_add(1, Ordering::SeqCst);
            let stopped = DaemonState::Stopped {
                reason: REMOVED.to_owned(),
            };
            slot.clone_from(&stopped);
            (inner.seams.emit)(&self.event_for(stopped));
        }
        // After the flag: an adopt that installs its link later sees the flag
        // and takes it down again itself.
        inner.link.set(None);
        *inner.client.lock() = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn refused_reason(state: &DaemonState) -> Option<RefusedReason> {
        match state {
            DaemonState::Refused { reason, .. } => Some(*reason),
            _ => None,
        }
    }

    #[test]
    fn every_connect_error_has_its_remote_state() {
        use RefusedReason as R;
        let io = || ConnectError::Io(std::io::Error::other("boom"));
        let cases: Vec<(ConnectError, Option<R>, &str)> = vec![
            (ConnectError::Unauthorized, Some(R::Unauthorized), "refused"),
            (ConnectError::KeyMismatch, Some(R::KeyMismatch), "refused"),
            (ConnectError::DeviceLimit, Some(R::DeviceLimit), "refused"),
            (
                ConnectError::Closed(CloseReason::Revoked),
                Some(R::Revoked),
                "refused",
            ),
            (
                ConnectError::Closed(CloseReason::Expired),
                Some(R::Expired),
                "refused",
            ),
            (ConnectError::Closed(CloseReason::Replaced), None, "failed"),
            (
                ConnectError::Refused {
                    code: "self_link".into(),
                },
                Some(R::Unauthorized),
                "refused",
            ),
            (
                ConnectError::VersionMismatch {
                    client: 1,
                    daemon: 2,
                    message: String::new(),
                },
                None,
                "mismatch",
            ),
            (
                ConnectError::RateLimited {
                    retry_after: Duration::from_secs(7),
                },
                None,
                "failed",
            ),
            (ConnectError::NotRunning, None, "failed"),
            (io(), None, "failed"),
            (ConnectError::NotOwner, None, "failed"),
            (ConnectError::Protocol("p".into()), None, "failed"),
            (ConnectError::Timeout, None, "failed"),
            (
                ConnectError::InvalidEndpoint("e".into()),
                Some(R::BadEndpoint),
                "refused",
            ),
            (ConnectError::Tls("t".into()), None, "failed"),
            (
                ConnectError::TlsSetup("s".into()),
                Some(R::TlsSetup),
                "refused",
            ),
            (ConnectError::Http(502), None, "failed"),
        ];
        for (error, reason, kind) in cases {
            let (state, _) = classify_remote(&error, "d1");
            assert_eq!(refused_reason(&state), reason, "{error:?}");
            let tag = match state {
                DaemonState::Refused { .. } => "refused",
                DaemonState::Mismatch { .. } => "mismatch",
                DaemonState::Failed { .. } => "failed",
                other => panic!("{error:?} gave {other:?}"),
            };
            assert_eq!(tag, kind, "{error:?}");
        }
    }

    #[test]
    fn only_a_rate_limit_names_a_floor() {
        let (_, floor) = classify_remote(
            &ConnectError::RateLimited {
                retry_after: Duration::from_secs(7),
            },
            "d1",
        );
        assert_eq!(floor, Some(Duration::from_secs(7)));
        let (_, floor) = classify_remote(&ConnectError::Timeout, "d1");
        assert_eq!(floor, None);
    }

    #[test]
    fn an_unreachable_remote_is_named_by_its_id() {
        let (state, _) = classify_remote(&ConnectError::NotRunning, "d1");
        let DaemonState::Failed { message } = state else {
            panic!("expected failed");
        };
        assert!(message.contains("d1"), "{message}");
    }

    #[test]
    fn the_wait_follows_the_table_and_a_floor_only_raises_it() {
        let table = [ms(1), ms(2), ms(5)];
        assert_eq!(wait_after(&table, 0, None), ms(1));
        assert_eq!(wait_after(&table, 2, None), ms(5));
        assert_eq!(wait_after(&table, 9, None), ms(5));
        assert_eq!(wait_after(&table, 0, Some(ms(40))), ms(40));
        assert_eq!(wait_after(&table, 2, Some(ms(3))), ms(5));
        assert_eq!(wait_after(&[], 0, None), Duration::ZERO);
    }

    #[test]
    fn the_remote_backoff_ends_at_thirty_seconds() {
        let t = Timings::default();
        let remote = DaemonKind::Remote {
            daemon_id: "d".into(),
        };
        let secs: Vec<u64> = t
            .backoff_for(&remote)
            .iter()
            .map(Duration::as_secs)
            .collect();
        assert_eq!(secs, [1, 2, 5, 10, 30]);
        let local: Vec<u64> = t
            .backoff_for(&DaemonKind::Local)
            .iter()
            .map(Duration::as_secs)
            .collect();
        assert_eq!(local, [1, 2, 5]);
    }

    #[test]
    fn a_remote_config_keeps_the_token_out_of_its_debug_output() {
        let config = Config::remote(
            "d1".into(),
            RemoteEndpoint {
                addr: "host:1".into(),
                key_hash: "ab".into(),
                token: "s3cret-token".into(),
            },
            "build".into(),
        );
        assert_eq!(
            config.kind,
            DaemonKind::Remote {
                daemon_id: "d1".into()
            }
        );
        assert!(!format!("{:?}", config.endpoint).contains("s3cret"));
    }

    #[test]
    fn a_refusal_message_names_no_secret() {
        for e in [
            ConnectError::Unauthorized,
            ConnectError::KeyMismatch,
            ConnectError::InvalidEndpoint("the token cannot be sent as a header".into()),
            ConnectError::TlsSetup("a detail naming the token".into()),
            ConnectError::Refused {
                code: "a code naming the token".into(),
            },
        ] {
            let (DaemonState::Refused { message, .. }, _) = classify_remote(&e, "d1") else {
                panic!("expected refused");
            };
            let lower = message.to_lowercase();
            assert!(!lower.contains("token"), "{message}");
            assert!(
                !lower.contains("code") && !lower.contains("hash"),
                "{message}"
            );
        }
    }
}
