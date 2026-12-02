//! Review-baseline requests: the four commands of the pending scope's
//! baseline model (#211, #221).
//!
//! `hunks` is a list of the review crate's `Hunk`, so it travels as a JSON
//! value and the dispatcher decodes it.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ReviewRequest {
    /// `review_pending`.
    Pending { room_id: String, cwd: String },
    /// `review_accept`; `path` absent accepts every pending file.
    Accept {
        room_id: String,
        cwd: String,
        path: Option<String>,
        hunks: Value,
        content_hash: Option<String>,
    },
    /// `review_reject`.
    Reject {
        room_id: String,
        cwd: String,
        path: String,
        hunks: Value,
        content_hash: Option<String>,
    },
    /// `review_discovery_start`; completes under `request_now`.
    DiscoveryStart { room_id: String, cwd: String },
}

impl ReviewRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Pending { .. } => "pending",
            Self::Accept { .. } => "accept",
            Self::Reject { .. } => "reject",
            Self::DiscoveryStart { .. } => "discoveryStart",
        }
    }
}
