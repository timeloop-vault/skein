//! Harness telemetry requests: attach, detach and reattach of Claude's JSONL
//! tail and opencode's SSE subscription (epic #50 L2c).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HarnessEventsRequest {
    /// `claude_events_attach`. Takes the Claude event stream.
    ClaudeAttach {
        harness_id: String,
        room_id: String,
        session_id: String,
        cwd: String,
        fresh_process: bool,
    },
    /// `claude_events_detach`.
    ClaudeDetach { harness_id: String },
    /// `claude_events_reattach`.
    ClaudeReattach { harness_id: String },
    /// `opencode_events_attach`. Takes the opencode event stream.
    OpencodeAttach {
        harness_id: String,
        room_id: String,
        cwd: String,
        port: u16,
        session_id: Option<String>,
        sidecar_generation: Option<u64>,
    },
    /// `opencode_events_detach`.
    OpencodeDetach { harness_id: String },
}

impl HarnessEventsRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::ClaudeAttach { .. } => "claudeAttach",
            Self::ClaudeDetach { .. } => "claudeDetach",
            Self::ClaudeReattach { .. } => "claudeReattach",
            Self::OpencodeAttach { .. } => "opencodeAttach",
            Self::OpencodeDetach { .. } => "opencodeDetach",
        }
    }
}
