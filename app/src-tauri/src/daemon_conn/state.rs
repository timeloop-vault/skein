//! What the app knows about its connection to skeind, as the webview sees it.

use serde::Serialize;
use skein_proto::wire::HostOs;

/// Why the app refuses to use a daemon it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MismatchKind {
    /// The two sides speak different protocol versions.
    Protocol,
    /// Same protocol, different build of the daemon.
    Build,
}

/// Why a remote daemon is refused for good (until the user acts): none of
/// these is retried by the app on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum RefusedReason {
    /// The host closed the live connection: the device was revoked.
    Revoked,
    /// The host closed the live connection: the device's access expired.
    Expired,
    /// The host does not accept the device token.
    Unauthorized,
    /// The host presents another key than the paired one.
    KeyMismatch,
    /// The device already holds its maximum number of connections.
    DeviceLimit,
    /// The host answered as another daemon than the configured one.
    WrongDaemon,
    /// The app holds no token for the host (the keychain has none).
    NoToken,
    /// The host's stored address or key can never work (not a usable
    /// address, key hash or header): remove the host and pair it again.
    BadEndpoint,
    /// This app could not set up its own TLS client. Pairing again would not
    /// help.
    TlsSetup,
}

/// The connection's state. `generation` increases by one on every successful
/// connect, so the webview can tell a new connection from the same one and
/// re-read its snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum DaemonState {
    Connecting,
    Connected {
        instance_id: String,
        build: String,
        generation: u64,
        /// The daemon's system, from its hello; absent = unknown.
        #[serde(skip_serializing_if = "Option::is_none")]
        os: Option<HostOs>,
    },
    Reconnecting,
    /// A daemon answered but the app will not use it; no link is installed.
    Mismatch {
        kind: MismatchKind,
        daemon: String,
        app: String,
    },
    /// An intentional stop: never reconnects. The local daemon stopped on
    /// purpose (by this app or announced by itself), or a remote host that
    /// was removed. A remote daemon announcing its stop does not end here:
    /// it is reconnected like a lost link.
    Stopped {
        reason: String,
    },
    Failed {
        message: String,
    },
    /// A remote daemon will not be used until the user acts (pair again,
    /// fix the host, retry): terminal, never retried by the app itself.
    Refused {
        reason: RefusedReason,
        message: String,
    },
}

/// One daemon's state as the webview gets it: on `skein://daemon-state` and
/// from `daemon_state`. The state's own fields stay at the top level, so a
/// reader that knows nothing of the daemon set sees what it always saw.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DaemonStateEvent {
    /// The daemon's persistent id; `None` for the local daemon until its
    /// first hello has been answered. Not called `daemon`: a `mismatch`
    /// state already has a field of that name (the daemon's version).
    pub daemon_id: Option<String>,
    pub is_local: bool,
    #[serde(flatten)]
    pub state: DaemonState,
}

impl DaemonState {
    #[cfg(test)]
    pub(crate) fn is_stopped(&self) -> bool {
        matches!(self, Self::Stopped { .. })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn wire(state: &DaemonState) -> serde_json::Value {
        serde_json::to_value(state).unwrap()
    }

    #[test]
    fn the_event_carries_the_daemon_beside_the_flattened_state() {
        let event = |daemon: Option<&str>, is_local, state| DaemonStateEvent {
            daemon_id: daemon.map(str::to_owned),
            is_local,
            state,
        };
        assert_eq!(
            serde_json::to_value(event(None, true, DaemonState::Connecting)).unwrap(),
            json!({"daemonId": null, "isLocal": true, "state": "connecting"})
        );
        assert_eq!(
            serde_json::to_value(event(
                Some("d1"),
                false,
                DaemonState::Connected {
                    instance_id: "i".into(),
                    build: "b".into(),
                    generation: 2,
                    os: Some(HostOs::Windows),
                }
            ))
            .unwrap(),
            json!({
                "daemonId": "d1", "isLocal": false, "state": "connected",
                "instanceId": "i", "build": "b", "generation": 2, "os": "windows"
            })
        );
        // A mismatch keeps its own `daemon` field next to the envelope's.
        assert_eq!(
            serde_json::to_value(event(
                Some("d1"),
                true,
                DaemonState::Mismatch {
                    kind: MismatchKind::Build,
                    daemon: "x".into(),
                    app: "y".into(),
                },
            ))
            .unwrap(),
            json!({
                "daemonId": "d1", "isLocal": true, "state": "mismatch",
                "kind": "build", "daemon": "x", "app": "y"
            })
        );
    }

    #[test]
    fn states_are_tagged_camel_case() {
        assert_eq!(
            wire(&DaemonState::Connecting),
            json!({"state": "connecting"})
        );
        assert_eq!(
            wire(&DaemonState::Reconnecting),
            json!({"state": "reconnecting"})
        );
        assert_eq!(
            wire(&DaemonState::Connected {
                instance_id: "i".into(),
                build: "b".into(),
                generation: 2,
                os: None,
            }),
            json!({"state": "connected", "instanceId": "i", "build": "b", "generation": 2})
        );
        assert_eq!(
            wire(&DaemonState::Mismatch {
                kind: MismatchKind::Protocol,
                daemon: "5".into(),
                app: "4".into()
            }),
            json!({"state": "mismatch", "kind": "protocol", "daemon": "5", "app": "4"})
        );
        assert_eq!(
            wire(&DaemonState::Stopped { reason: "r".into() }),
            json!({"state": "stopped", "reason": "r"})
        );
        assert_eq!(
            wire(&DaemonState::Failed {
                message: "m".into()
            }),
            json!({"state": "failed", "message": "m"})
        );
    }

    #[test]
    fn refused_carries_a_camel_case_reason_and_a_message() {
        use RefusedReason::*;
        let cases = [
            (Revoked, "revoked"),
            (Expired, "expired"),
            (Unauthorized, "unauthorized"),
            (KeyMismatch, "keyMismatch"),
            (DeviceLimit, "deviceLimit"),
            (WrongDaemon, "wrongDaemon"),
            (NoToken, "noToken"),
            (BadEndpoint, "badEndpoint"),
            (TlsSetup, "tlsSetup"),
        ];
        for (reason, name) in cases {
            assert_eq!(
                wire(&DaemonState::Refused {
                    reason,
                    message: "m".into()
                }),
                json!({"state": "refused", "reason": name, "message": "m"})
            );
        }
    }
}
