//! The webview's side of the daemon's prompt delivery (#733): a manual
//! send, "deliver held mail now", the client-only facts the gate needs
//! (composer draft, keystroke counter) and the held-mail snapshot.
//! Forwarders to the daemon's dispatcher (#794); the logic is in
//! `skein-daemon`'s `dispatch/delivery.rs`. The two plain `fn`s forward with
//! `now_json`, the async ones with `call_json`.

use skein_proto::Request;
use skein_proto::request::DeliveryRequest;

use super::link::{Link, call_json, now_json};

fn delivery(request: DeliveryRequest) -> Request {
    Request::Delivery(request)
}

/// Sends a prompt the user composed into the harness's PTY.
#[tauri::command]
pub(crate) async fn harness_send_prompt(
    harness_id: String,
    body: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = DeliveryRequest::SendPrompt { harness_id, body };
    call_json(&link, delivery(request)).await
}

/// Read-only: would the send gate (`send`) or the file-drop gate (`insert`)
/// allow this now? Never writes to the PTY or changes delivery state.
/// `mode` is the daemon's `GateMode`, decoded by the dispatcher.
#[tauri::command]
pub(crate) async fn harness_gate_check(
    harness_id: String,
    body: Option<String>,
    mode: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = DeliveryRequest::GateCheck {
        harness_id,
        body,
        mode,
    };
    call_json(&link, delivery(request)).await
}

/// Delivers the harness's held mail now, past the draft guard.
#[tauri::command]
pub(crate) async fn mail_deliver_now(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        delivery(DeliveryRequest::MailDeliverNow { harness_id }),
    )
    .await
}

/// The composer draft and keystroke counter only the client can see.
/// `report` is the webview's own per-harness rising number: invokes can be
/// handled out of order and the daemon keeps only the newest. A plain
/// command: the daemon takes one mutex and sends on a channel, never waits.
/// `draft` is `{held, reason?}`, decoded by the dispatcher.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn harness_client_facts(
    harness_id: String,
    draft: serde_json::Value,
    user_input_seq: u64,
    report: u64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = DeliveryRequest::ClientFacts {
        harness_id,
        draft,
        user_input_seq,
        report,
    };
    now_json(&link, delivery(request), None)
}

/// Harness ids whose mail is currently held by the draft guard, with the
/// event seq they are current to (read before the set, in the daemon).
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn mail_held_snapshot(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    now_json(&link, delivery(DeliveryRequest::MailHeldSnapshot), None)
}
