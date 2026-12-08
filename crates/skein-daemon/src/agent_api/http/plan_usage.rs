//! The status line route (#900): the injected Claude status line command
//! posts Claude Code's status line JSON here, and the plan-usage model
//! learns the rate-limit windows from it. Not an agent verb. Any holder of a
//! room token, including an agent in that room, can post a report, and the
//! latest report wins account-wide; this is accepted because the figure is
//! display only.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::Value;

use super::super::state::AgentApiState;
use super::{authenticate, refuse};
use crate::plan_usage::PLAN_USAGE_EVENT;

/// `POST /api/harness/plan-usage`. The body is the whole status line JSON,
/// which is Claude Code's shape and not ours to police: a body that is not
/// JSON, or has no `rate_limits`, changes nothing and still answers 204, so
/// a status line that changes shape never breaks the harness. The harness
/// header is attribution only (the caller's id as `authenticate` read it);
/// it is not required to name a harness the room contains. The body is
/// never logged.
pub(super) async fn api_harness_plan_usage(
    State(state): State<Arc<AgentApiState>>,
    headers: HeaderMap,
    body: String,
) -> Response {
    let caller = match authenticate(&state, &headers) {
        Ok(c) => c,
        Err(e) => return refuse(&e),
    };
    let Ok(status_line) = serde_json::from_str::<Value>(&body) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    let now_ms = u64::try_from(crate::review::now_ms()).unwrap_or(0);
    if status_line.get("rate_limits").is_none() {
        return StatusCode::NO_CONTENT.into_response();
    }
    tracing::debug!(
        room_id = %caller.room_id,
        harness_id = caller.harness_id.as_deref(),
        "agent api: plan usage report"
    );
    let Some(report) = state
        .plan_usage
        .report(&status_line, caller.harness_id.as_deref(), now_ms)
    else {
        return StatusCode::NO_CONTENT.into_response();
    };
    if let Some(events) = state.events.as_ref()
        && let Err(e) = crate::event_sink::emit(events.as_ref(), PLAN_USAGE_EVENT, &report)
    {
        tracing::warn!(error = %e, "agent api: plan-usage emit failed");
    }
    StatusCode::NO_CONTENT.into_response()
}
