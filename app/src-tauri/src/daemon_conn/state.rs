//! What the app knows about its connection to skeind, as the webview sees it.

use serde::Serialize;

/// Why the app refuses to use a daemon it reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MismatchKind {
    /// The two sides speak different protocol versions.
    Protocol,
    /// Same protocol, different build of the daemon.
    Build,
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
    },
    Reconnecting,
    /// A daemon answered but the app will not use it; no link is installed.
    Mismatch {
        kind: MismatchKind,
        daemon: String,
        app: String,
    },
    /// An intentional stop (update install, stop on quit): never reconnects.
    Stopped {
        reason: String,
    },
    Failed {
        message: String,
    },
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
                generation: 2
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
}
