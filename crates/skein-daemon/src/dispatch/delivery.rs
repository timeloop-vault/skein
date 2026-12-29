//! The prompt-delivery group (#794): the webview's side of the daemon's
//! delivery worker (#733). `ClientFacts` and `MailHeldSnapshot` are plain
//! functions in the app and never await, so they complete under
//! `DaemonLink::request_now`.

use skein_proto::Response;
use skein_proto::request::DeliveryRequest;

use super::{Dispatcher, arg, json, spawn_guarded};
use crate::prompt_delivery::{DeliveryHandle, DraftState, GateMode, Refusal, RefusalCode};

/// The outcome of a send, as the webview reads it.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SendResult {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<RefusalCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
}

impl From<Result<(), Refusal>> for SendResult {
    fn from(r: Result<(), Refusal>) -> Self {
        match r {
            Ok(()) => Self {
                ok: true,
                code: None,
                reason: None,
            },
            Err(e) => Self {
                ok: false,
                code: Some(e.code),
                reason: Some(e.reason),
            },
        }
    }
}

/// What the composer holds, as the client reports it.
#[derive(Debug, serde::Deserialize)]
struct ClientDraft {
    held: bool,
    #[serde(default)]
    reason: Option<String>,
}

impl From<ClientDraft> for DraftState {
    fn from(d: ClientDraft) -> Self {
        if d.held {
            Self::Held {
                reason: d
                    .reason
                    .unwrap_or_else(|| "the composer holds a draft".to_owned()),
            }
        } else {
            Self::Clean
        }
    }
}

/// The held-mail set and the event seq it is current to.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HeldSnapshot {
    seq: u64,
    harness_ids: Vec<String>,
}

/// The handle's calls wait on the delivery worker, so they run on the
/// blocking pool, never on a runtime thread.
async fn blocking_send(
    handle: DeliveryHandle,
    f: impl FnOnce(DeliveryHandle) -> Result<(), Refusal> + Send + 'static,
) -> Result<SendResult, String> {
    spawn_guarded(move || f(handle).into())?
        .await
        .map_err(|e| e.to_string())
}

pub(super) async fn dispatch(d: &Dispatcher, request: DeliveryRequest) -> Response {
    let handle = d.delivery.clone();
    match request {
        DeliveryRequest::SendPrompt {
            harness_id,
            body,
            images,
        } => {
            json(&blocking_send(handle, move |h| h.send_manual(&harness_id, &body, images)).await?)
        }
        DeliveryRequest::GateCheck {
            harness_id,
            body,
            mode,
        } => {
            let mode: GateMode = arg("harness_gate_check", "mode", mode)?;
            json(
                &blocking_send(handle, move |h| h.check(&harness_id, body.as_deref(), mode))
                    .await?,
            )
        }
        DeliveryRequest::MailDeliverNow { harness_id } => {
            json(&blocking_send(handle, move |h| h.deliver_now(&harness_id)).await?)
        }
        DeliveryRequest::ClientFacts {
            harness_id,
            draft,
            user_input_seq,
            report,
        } => {
            let draft: ClientDraft = arg("harness_client_facts", "draft", draft)?;
            handle.report_client_facts(&harness_id, draft.into(), user_input_seq, report);
            json(&())
        }
        DeliveryRequest::MailHeldSnapshot => {
            // The seq is read BEFORE the set: the daemon updates the set
            // before it emits `mail-held`, so every event at or below `seq`
            // is already in `harness_ids`.
            let seq = d.event_seq.current();
            json(&HeldSnapshot {
                seq,
                harness_ids: handle.held_snapshot(),
            })
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &DeliveryRequest) -> bool {
    match request {
        DeliveryRequest::SendPrompt { .. }
        | DeliveryRequest::GateCheck { .. }
        | DeliveryRequest::MailDeliverNow { .. } => true,
        DeliveryRequest::ClientFacts { .. } | DeliveryRequest::MailHeldSnapshot => false,
    }
}
