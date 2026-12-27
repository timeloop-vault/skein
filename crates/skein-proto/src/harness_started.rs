//! The event the daemon emits when it starts a harness, as a PTY process (#842)
//! or a structured session (#974): whether it resumed a stored conversation or started fresh, and who asked.
//! Pure data; the daemon's runner builds and emits it.

use serde::{Deserialize, Serialize};

/// Name of the event [`HarnessStarted`] is broadcast on.
pub const HARNESS_STARTED_EVENT: &str = "skein://harness-started";

/// What the start did with the harness's conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StartKind {
    /// A new conversation: no stored session, one the probe did not find or
    /// could not vouch for, or a tool with no sessions.
    Fresh,
    /// The argv resumes a stored session (Claude `--resume`, opencode
    /// `--session`, Hermes `--resume`), or the structured session loaded it.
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

/// One new PTY process or structured session was started for a harness. Not
/// emitted when a request found one already running, nor for a refused or
/// failed start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessStarted {
    pub room_id: String,
    pub harness_id: String,
    pub start: StartKind,
    pub initiator: StartInitiator,
    /// The session id the harness runs under, when the record has one.
    pub session_id: Option<String>,
    /// A stored id did not carry over: the tool could not see it (#679), or
    /// the probe did not find the session.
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
