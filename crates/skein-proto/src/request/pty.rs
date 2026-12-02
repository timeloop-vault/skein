//! PTY requests: write, resize, redraw and the opencode scan. Spawning and
//! killing belong to the runner group.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PtyRequest {
    /// `pty_write`.
    Write {
        id: String,
        data: String,
        attach_id: Option<u64>,
    },
    /// `pty_resize`.
    Resize {
        id: String,
        rows: u16,
        cols: u16,
        attach_id: Option<u64>,
    },
    /// `pty_request_redraw`.
    RequestRedraw { id: String, attach_id: u64 },
    /// `pty_scan_opencode`.
    ScanOpencode { id: String },
}

impl PtyRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Write { .. } => "write",
            Self::Resize { .. } => "resize",
            Self::RequestRedraw { .. } => "requestRedraw",
            Self::ScanOpencode { .. } => "scanOpencode",
        }
    }
}
