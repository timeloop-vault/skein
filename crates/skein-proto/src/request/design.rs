//! The design surface's commands (#433): preview base URL, previewable
//! entries and the reload watcher. The folder always comes from the room.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DesignRequest {
    /// `design_preview_base`.
    PreviewBase { room_id: String },
    /// `design_list_entries`.
    ListEntries { room_id: String },
    /// `design_watch_start`; takes a unit stream.
    WatchStart { room_id: String },
    /// `design.fetch` (#992): one page of one preview file, served by the
    /// same logic as the loopback route. `path` is relative to the room
    /// folder and already percent-decoded; `query` is the raw query string.
    /// The reply is `Reply::Bytes`, see [`crate::design_fetch`].
    Fetch {
        room_id: String,
        path: String,
        query: Option<String>,
        offset: u64,
    },
}

impl DesignRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::PreviewBase { .. } => "previewBase",
            Self::ListEntries { .. } => "listEntries",
            Self::WatchStart { .. } => "watchStart",
            Self::Fetch { .. } => "fetch",
        }
    }
}
