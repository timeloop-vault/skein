//! Resume-probe requests: does a harness tool's own store still hold a
//! session id, and which Hermes session belongs to which harness.

use serde::{Deserialize, Serialize};

use crate::resume::PendingDto;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ResumeRequest {
    /// `opencode_list_sessions`.
    OpencodeListSessions { cwd: String },
    /// `opencode_session_exists`.
    OpencodeSessionExists { id: String, v2: Option<bool> },
    /// `claude_session_exists`.
    ClaudeSessionExists { id: String },
    /// `hermes_session_exists`.
    HermesSessionExists { id: String, profile: Option<String> },
    /// `hermes_claim_session`.
    HermesClaimSession {
        cwd: String,
        harness_id: String,
        pending: Vec<PendingDto>,
        claimed: Vec<String>,
        local_minus_utc_minutes: i32,
        profile: Option<String>,
    },
    /// `claude_transcript_stat`.
    ClaudeTranscriptStat { session_id: String, cwd: String },
}

impl ResumeRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::OpencodeListSessions { .. } => "opencodeListSessions",
            Self::OpencodeSessionExists { .. } => "opencodeSessionExists",
            Self::ClaudeSessionExists { .. } => "claudeSessionExists",
            Self::HermesSessionExists { .. } => "hermesSessionExists",
            Self::HermesClaimSession { .. } => "hermesClaimSession",
            Self::ClaudeTranscriptStat { .. } => "claudeTranscriptStat",
        }
    }
}
