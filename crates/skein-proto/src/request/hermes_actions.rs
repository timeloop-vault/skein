//! Hermes `state.db` tail requests: start, stop and the end-of-turn cost.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HermesActionsRequest {
    /// `hermes_actions_attach`.
    Attach {
        harness_id: String,
        room_id: String,
        session_id: String,
        hermes_profile: Option<String>,
        resumed: Option<bool>,
    },
    /// `hermes_actions_detach`.
    Detach { harness_id: String },
    /// `hermes_actions_turn_end`.
    TurnEnd { harness_id: String },
}

impl HermesActionsRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Attach { .. } => "attach",
            Self::Detach { .. } => "detach",
            Self::TurnEnd { .. } => "turnEnd",
        }
    }
}
