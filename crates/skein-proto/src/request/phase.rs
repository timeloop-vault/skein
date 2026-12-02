//! Phase requests: the two commands that carry the harness phase machine's
//! client-only inputs in and its snapshot out.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PhaseRequest {
    /// `harness_phase_input`; `input` is the daemon's `ClientPhaseInput`.
    Input {
        harness_id: String,
        input: serde_json::Value,
    },
    /// `harness_phase_snapshot`.
    Snapshot,
}

impl PhaseRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Input { .. } => "input",
            Self::Snapshot => "snapshot",
        }
    }
}
