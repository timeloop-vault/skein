//! The structured (ACP) harness commands (#937, #938): the update stream,
//! the open permission dialogs and questions, answering one, stopping the turn and
//! folder trust.
//! Forwarders to the daemon's `dispatch/structured.rs`.

use skein_daemon::dispatch::ClientStream;
use skein_proto::Request;
use skein_proto::request::StructuredRequest;
use skein_proto::structured::{PermissionAnswer, QuestionAnswer, StructuredStreamItem};
use tauri::ipc::Channel;

use super::link::{DaemonArg, call_json, call_json_stream};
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
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let stream = ClientStream::Structured(Box::new(TauriChannelSink::new(on_item)));
    call_json_stream(
        &daemon,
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
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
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
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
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
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::PermissionAnswer {
            harness_id,
            request_id,
            outcome,
        }),
    )
    .await
}

/// Pending questions, oldest first: one harness's, or every one of the daemon.
#[tauri::command]
pub(crate) async fn structured_questions(
    harness_id: Option<String>,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::Questions { harness_id }),
    )
    .await
}

/// Answer or decline one question call; `question_id` is the `id`
/// `structured_questions` gave.
#[tauri::command]
pub(crate) async fn structured_question_answer(
    harness_id: String,
    question_id: String,
    outcome: QuestionAnswer,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::QuestionAnswer {
            harness_id,
            question_id,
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
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::SetConfigOption {
            harness_id,
            config_id,
            value,
        }),
    )
    .await
}

/// Whether the harness's folder is trusted and what it brings (#1120);
/// replies the daemon's `FolderTrustReport`.
#[tauri::command]
pub(crate) async fn structured_folder_trust(
    harness_id: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::FolderTrust { harness_id }),
    )
    .await
}

/// Trust the folder and start the harness; `token` is the report's. Replies
/// null.
#[tauri::command]
pub(crate) async fn structured_folder_trust_accept(
    harness_id: String,
    token: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::FolderTrustAccept { harness_id, token }),
    )
    .await
}

/// The folders in Skein's own trust record (#1134); replies the daemon's
/// `TrustedFolders`.
#[tauri::command]
pub(crate) async fn structured_trusted_folders(
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(&daemon, structured(StructuredRequest::TrustedFolders)).await
}

/// Forget one trusted folder; `key` is the list's. Replies null.
#[tauri::command]
pub(crate) async fn structured_trusted_folder_remove(
    key: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::TrustedFolderRemove { key }),
    )
    .await
}

/// Ask the session to stop the current turn.
#[tauri::command]
pub(crate) async fn structured_cancel_turn(
    harness_id: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        structured(StructuredRequest::CancelTurn { harness_id }),
    )
    .await
}
