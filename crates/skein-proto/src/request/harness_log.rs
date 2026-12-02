//! The `harness_events` / `harness_actions` log queries (newest first).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HarnessLogRequest {
    /// `db_recent_harness_events_by_harness`.
    EventsByHarness {
        harness_id: String,
        since_ms: i64,
        limit: i64,
    },
    /// `db_recent_harness_events_by_room`.
    EventsByRoom {
        room_id: String,
        since_ms: i64,
        limit: i64,
    },
    /// `db_recent_harness_actions_by_harness`.
    ActionsByHarness {
        harness_id: String,
        since_ms: i64,
        limit: i64,
    },
    /// `db_recent_harness_actions_by_room`.
    ActionsByRoom {
        room_id: String,
        since_ms: i64,
        limit: i64,
    },
    /// `db_recent_harness_actions_by_room_and_kind`.
    ActionsByRoomAndKind {
        room_id: String,
        kind: String,
        since_ms: i64,
        limit: i64,
    },
    /// `db_harness_context_sizes`.
    ContextSizes { harness_ids: Vec<String> },
}

impl HarnessLogRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::EventsByHarness { .. } => "eventsByHarness",
            Self::EventsByRoom { .. } => "eventsByRoom",
            Self::ActionsByHarness { .. } => "actionsByHarness",
            Self::ActionsByRoom { .. } => "actionsByRoom",
            Self::ActionsByRoomAndKind { .. } => "actionsByRoomAndKind",
            Self::ContextSizes { .. } => "contextSizes",
        }
    }
}
