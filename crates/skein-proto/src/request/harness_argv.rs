//! Argv construction requests: the daemon builds the argv a harness starts
//! (or resumes) with.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum HarnessArgvRequest {
    /// `harness_fresh_cmd`; `input` is the daemon's `FreshCmdInput`.
    FreshCmd { input: serde_json::Value },
    /// `rooms_resume_cmds`; `input` is the daemon's `ResumeRoomsInput`.
    RoomsResumeCmds { input: serde_json::Value },
}

impl HarnessArgvRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::FreshCmd { .. } => "freshCmd",
            Self::RoomsResumeCmds { .. } => "roomsResumeCmds",
        }
    }
}
