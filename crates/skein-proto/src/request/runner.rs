//! Harness-runner requests (#731): ask for a harness to be running, stop it,
//! report its session id and detach a view.

use serde::{Deserialize, Serialize};

use crate::rooms::LaunchMode;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RunnerRequest {
    /// `harness_ensure_running`. Takes the terminal's PTY event stream.
    EnsureRunning {
        room_id: String,
        harness_id: String,
        rows: u16,
        cols: u16,
        env_profile: Option<String>,
        expect_cmd: Option<Vec<String>>,
        expect_launch: Option<LaunchMode>,
        run_shell: Option<Vec<String>>,
    },
    /// `harness_stop`.
    Stop { harness_id: String },
    /// `harness_session_report`; `report` is the daemon's `SessionReport`.
    SessionReport {
        room_id: String,
        harness_id: String,
        report: serde_json::Value,
    },
    /// `harness_detach`.
    Detach {
        harness_id: String,
        attach_id: Option<u64>,
    },
}

impl RunnerRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::EnsureRunning { .. } => "ensureRunning",
            Self::Stop { .. } => "stop",
            Self::SessionReport { .. } => "sessionReport",
            Self::Detach { .. } => "detach",
        }
    }
}
