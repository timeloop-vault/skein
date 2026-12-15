//! The resume-probe group (#794): what the app's `resume.rs` commands did.
//! `ClaudeTranscriptStat` is a plain function in the app (one stat, inline),
//! so its arm never awaits and completes under `DaemonLink::request_now`.

use skein_proto::Response;
use skein_proto::request::ResumeRequest;

use super::{Dispatcher, json};
use crate::resume::{
    claude_session_exists, claude_transcript_stat, hermes_claim_session, hermes_session_exists,
    opencode_list_sessions, opencode_session_exists, profile_db,
};

pub(super) async fn dispatch(d: &Dispatcher, request: ResumeRequest) -> Response {
    match request {
        ResumeRequest::OpencodeListSessions { cwd } => json(&opencode_list_sessions(cwd).await?),
        ResumeRequest::OpencodeSessionExists { id, v2 } => {
            json(&opencode_session_exists(id, v2.unwrap_or(false)).await?)
        }
        ResumeRequest::ClaudeSessionExists { id } => json(&claude_session_exists(id).await?),
        ResumeRequest::HermesSessionExists { id, profile } => {
            let settings = d.spawn_env.snapshot();
            json(
                &hermes_session_exists(move || profile_db(&settings, profile.as_deref()), id)
                    .await?,
            )
        }
        ResumeRequest::HermesClaimSession {
            cwd,
            harness_id,
            pending,
            claimed,
            local_minus_utc_minutes,
            profile,
        } => {
            let settings = d.spawn_env.snapshot();
            json(
                &hermes_claim_session(
                    move || profile_db(&settings, profile.as_deref()),
                    cwd,
                    harness_id,
                    pending,
                    claimed,
                    local_minus_utc_minutes,
                )
                .await?,
            )
        }
        ResumeRequest::ClaudeTranscriptStat { session_id, cwd } => {
            json(&claude_transcript_stat(&session_id, &cwd)?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &ResumeRequest) -> bool {
    match request {
        ResumeRequest::OpencodeListSessions { .. }
        | ResumeRequest::OpencodeSessionExists { .. }
        | ResumeRequest::ClaudeSessionExists { .. }
        | ResumeRequest::HermesSessionExists { .. }
        | ResumeRequest::HermesClaimSession { .. } => true,
        ResumeRequest::ClaudeTranscriptStat { .. } => false,
    }
}
