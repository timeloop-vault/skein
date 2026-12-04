//! Asking the clients for a design verb: capability check, first-success,
//! and the answering client for the screenshot (#797).

use std::time::Duration;

use serde_json::{Value, json};
use skein_proto::wire::Capability;

use super::shared::frontend_error;
use super::{VerbError, VerbResult};
use crate::agent_api::auth::Caller;
use crate::agent_api::state::AgentApiState;
use crate::client_router::Responder;

pub(super) fn log_outcome(verb: &str, caller_room: &str, harness: &str, outcome: &str) {
    tracing::info!(
        caller_room = %caller_room,
        harness = %harness,
        outcome = %outcome,
        "agent_api: {verb}"
    );
}

/// The refusal for a verb that needs the Skein window when none is
/// attached (D4, #734). `Refused` (403), like the other "the pane cannot
/// answer" refusals (`not_visible`, `not_mounted`).
fn no_client() -> VerbError {
    VerbError::Refused("no_client: this verb needs the Skein window, and none is attached".into())
}

/// Ask the frontend, mapping its error string the way `open_harness` does.
/// With no client attached it refuses `no_client` without asking, so this
/// is the one shared point for that rule; callers have already run their
/// argument checks, kill switch, rate cap and harness resolution.
pub(super) async fn ask(
    state: &AgentApiState,
    verb: &str,
    caller: &Caller,
    harness_id: &str,
    kind: &str,
    args: Value,
    timeout: Duration,
) -> VerbResult<Value> {
    ask_from(state, verb, caller, harness_id, kind, args, timeout)
        .await
        .map(|(_, answer)| answer)
}

/// [`ask`], also naming the client that answered.
pub(super) async fn ask_from(
    state: &AgentApiState,
    verb: &str,
    caller: &Caller,
    harness_id: &str,
    kind: &str,
    args: Value,
    timeout: Duration,
) -> VerbResult<(Responder, Value)> {
    if !state.has_client_for(Capability::Design) {
        log_outcome(verb, &caller.room_id, harness_id, "no_client");
        return Err(no_client());
    }
    match state.request_frontend_from(kind, args, timeout).await {
        Ok(v) => {
            log_outcome(verb, &caller.room_id, harness_id, "ok");
            Ok(v)
        }
        Err(e) => {
            let err = frontend_error(&e);
            log_outcome(verb, &caller.room_id, harness_id, err.message());
            Err(err)
        }
    }
}

/// The frontend's object with `harnessId` added, so a caller that relied
/// on the single-harness default learns which one answered.
pub(super) fn with_harness_id(mut answer: Value, harness_id: &str) -> VerbResult<Value> {
    match answer.as_object_mut() {
        Some(obj) => {
            obj.entry("harnessId").or_insert_with(|| json!(harness_id));
            Ok(answer)
        }
        None => Err(VerbError::Unavailable(
            "the app returned an unexpected (non-object) answer".into(),
        )),
    }
}
