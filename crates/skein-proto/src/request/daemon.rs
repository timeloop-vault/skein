//! The daemon's own lifecycle (#798): a status snapshot and a stop request.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DaemonRequest {
    /// The pid and the harnesses with a live process; replies `DaemonStatus`.
    Status,
    /// Ask a standalone daemon to shut down; replies the `DaemonStatus` it
    /// is about to end, or an error when it is embedded.
    Stop,
    /// Drain the daemon's perf span aggregates (#892); replies
    /// `Vec<NamedSpan>`. Reading resets them.
    PerfSpans,
}

impl DaemonRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Stop => "stop",
            Self::PerfSpans => "perfSpans",
        }
    }
}
