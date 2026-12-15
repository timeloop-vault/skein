//! The event the daemon emits when it starts a PTY harness (#842): whether the
//! process resumed a stored conversation or started fresh, and who asked.
//! Pure data; the daemon's runner builds and emits it.

use serde::{Deserialize, Serialize};

/// Name of the event [`HarnessStarted`] is broadcast on.
pub const HARNESS_STARTED_EVENT: &str = "skein://harness-started";

/// What the spawned argv does with the harness's conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartKind {
    /// A new conversation: no stored session, one the probe did not find or
    /// could not vouch for, or a tool with no sessions.
    Fresh,
    /// The argv resumes a stored session (Claude `--resume`, opencode
    /// `--session`, Hermes `--resume`).
    Resumed,
    /// The post-exit shell, not the tool.
    Shell,
}

/// Who caused the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartInitiator {
    /// A client's view asked (`ensure_running` on mount, Restart, Enter for a
    /// shell).
    View,
    /// The daemon's reconcile worker started a harness the record wants
    /// running (daemon start, a rooms load, a changed spec).
    Reconcile,
    /// An agent verb (`create_room`, `open_harness`).
    Agent,
}

/// One new PTY process was started for a harness. Not emitted when a request
/// only attached to a running process, nor for a refused or failed spawn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessStarted {
    pub room_id: String,
    pub harness_id: String,
    pub start: StartKind,
    pub initiator: StartInitiator,
    /// The session id the process runs under, when the record has one.
    pub session_id: Option<String>,
    /// A stored id the running tool could not see was dropped (#679).
    pub session_dropped: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wire_form_is_pinned() {
        let e = HarnessStarted {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            start: StartKind::Resumed,
            initiator: StartInitiator::Reconcile,
            session_id: Some("s1".to_owned()),
            session_dropped: false,
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"roomId":"r1","harnessId":"h1","start":"resumed","initiator":"reconcile","sessionId":"s1","sessionDropped":false}"#
        );
        let back: HarnessStarted =
            serde_json::from_str(&serde_json::to_string(&e).unwrap()).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn every_name_is_pinned() {
        for (kind, name) in [
            (StartKind::Fresh, "fresh"),
            (StartKind::Resumed, "resumed"),
            (StartKind::Shell, "shell"),
        ] {
            assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{name}\""));
        }
        for (who, name) in [
            (StartInitiator::View, "view"),
            (StartInitiator::Reconcile, "reconcile"),
            (StartInitiator::Agent, "agent"),
        ] {
            assert_eq!(serde_json::to_string(&who).unwrap(), format!("\"{name}\""));
        }
        assert_eq!(HARNESS_STARTED_EVENT, "skein://harness-started");
    }
}
