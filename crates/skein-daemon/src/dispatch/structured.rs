//! The structured-mode group (#937): the open permission dialogs of a
//! structured Claude harness, answering one, and stopping the turn. Errors
//! read `<code>: <sentence>` so a client can branch on the code. Nothing here
//! is an agent verb: an agent must never answer its own dialog.

use skein_proto::Response;
use skein_proto::request::StructuredRequest;
use skein_proto::structured::PermissionAnswer;

use super::{Dispatcher, blocking, json};
use crate::acp::PermissionOutcome;

/// The harness exists and its record is structured.
fn structured_harness(d: &Dispatcher, harness_id: &str) -> Result<(), String> {
    match d.rooms.find_harness(harness_id) {
        None => Err("unknown_harness: no such harness".to_owned()),
        Some((_, h)) if !h.is_structured() => {
            Err("not_structured: this harness does not run in structured mode".to_owned())
        }
        Some(_) => Ok(()),
    }
}

impl From<PermissionAnswer> for PermissionOutcome {
    fn from(answer: PermissionAnswer) -> Self {
        match answer {
            PermissionAnswer::Selected { option_id } => Self::Selected(option_id),
            PermissionAnswer::Cancelled => Self::Cancelled,
        }
    }
}

pub(super) async fn dispatch(d: &Dispatcher, request: StructuredRequest) -> Response {
    match request {
        StructuredRequest::Permissions { harness_id } => {
            structured_harness(d, &harness_id)?;
            json(&d.structured.pending(&harness_id))
        }
        StructuredRequest::PermissionAnswer {
            harness_id,
            request_id,
            outcome,
        } => {
            structured_harness(d, &harness_id)?;
            let permissions = std::sync::Arc::clone(&d.structured);
            let outcome = PermissionOutcome::from(outcome);
            // Blocking: the answer is a write to the adapter's pipe.
            blocking(move || {
                permissions
                    .answer(&harness_id, &request_id, &outcome)
                    .map_err(|e| e.to_string())
            })
            .await?;
            json(&())
        }
        StructuredRequest::CancelTurn { harness_id } => {
            structured_harness(d, &harness_id)?;
            let runner = std::sync::Arc::clone(&d.harness_runner);
            blocking(move || {
                runner.structured_cancel_turn(&harness_id).map_err(|e| {
                    if runner.structured_live(&harness_id) {
                        format!("send_failed: {e}")
                    } else {
                        "not_running: the structured session is not running".to_owned()
                    }
                })
            })
            .await?;
            json(&())
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &StructuredRequest) -> bool {
    match request {
        StructuredRequest::PermissionAnswer { .. } | StructuredRequest::CancelTurn { .. } => true,
        StructuredRequest::Permissions { .. } => false,
    }
}
