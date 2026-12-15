//! The structured (ACP) harness commands (#937, #938): the update stream,
//! the open permission dialogs, answering one, and stopping the turn.
//! Forwarders to the daemon's `dispatch/structured.rs`.

use skein_daemon::dispatch::ClientStream;
use skein_proto::Request;
use skein_proto::request::StructuredRequest;
use skein_proto::structured::{PermissionAnswer, StructuredStreamItem};
use tauri::ipc::Channel;

use super::link::{Link, call_json, call_json_stream};
use crate::tauri_stream_sink::TauriChannelSink;

fn structured(request: StructuredRequest) -> Request {
    Request::Structured(request)
}

/// Open a structured harness's update stream over `on_item`; replies
/// `{ "attachId": n }`.
#[tauri::command]
pub(crate) async fn structured_attach(
    harness_id: String,
    on_item: Channel<StructuredStreamItem>,
    page_gen: Option<u64>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let stream = ClientStream::Structured(Box::new(TauriChannelSink::new(on_item)));
    call_json_stream(
        &link,
        structured(StructuredRequest::Attach { harness_id }),
        stream,
        page_gen,
    )
    .await
}

/// Close the stream an attach opened.
#[tauri::command]
pub(crate) async fn structured_detach(
    harness_id: String,
    attach_id: u64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        structured(StructuredRequest::Detach {
            harness_id,
            attach_id,
        }),
    )
    .await
}

/// The harness's pending permission dialogs, oldest first.
#[tauri::command]
pub(crate) async fn structured_permissions(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        structured(StructuredRequest::Permissions { harness_id }),
    )
    .await
}

/// Answer one dialog; `request_id` is echoed as `structured_permissions`
/// gave it.
#[tauri::command]
pub(crate) async fn structured_permission_answer(
    harness_id: String,
    request_id: serde_json::Value,
    outcome: PermissionAnswer,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        structured(StructuredRequest::PermissionAnswer {
            harness_id,
            request_id,
            outcome,
        }),
    )
    .await
}

/// Set one session option (model, mode, ...); replies null once the adapter
/// confirmed it, and the new list arrives on the update stream.
#[tauri::command]
pub(crate) async fn structured_set_config_option(
    harness_id: String,
    config_id: String,
    value: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        structured(StructuredRequest::SetConfigOption {
            harness_id,
            config_id,
            value,
        }),
    )
    .await
}

/// Ask the session to stop the current turn.
#[tauri::command]
pub(crate) async fn structured_cancel_turn(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        structured(StructuredRequest::CancelTurn { harness_id }),
    )
    .await
}
