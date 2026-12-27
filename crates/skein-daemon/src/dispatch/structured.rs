//! The structured-mode group (#937): the open permission dialogs of a
//! structured Claude harness, answering one, and stopping the turn. Errors
//! read `<code>: <sentence>` so a client can branch on the code. Nothing here
//! is an agent verb: an agent must never answer its own dialog. `attach` (#938)
//! is the one command that takes a stream: the harness's update stream.
//! The list of trusted folders and its removal (#1134) are in
//! `trusted_folders`.

use skein_proto::request::StructuredRequest;
use skein_proto::structured::PermissionAnswer;
use skein_proto::structured::StructuredAttached;
use skein_proto::{RequestName, Response};

use super::{
    ClientStream, ConnectionOrigin, Dispatcher, blocking, json, missing_stream, reject_stream,
    trusted_folders,
};
use crate::acp::PermissionOutcome;
use crate::harness_runner::{SetConfigError, TrustError};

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

/// `local` or `remote`, for a request about folder trust. `peer_scope` has
/// refused a peer daemon already: folder trust is the user's decision.
fn origin_label(origin: &ConnectionOrigin) -> Result<&'static str, String> {
    match origin {
        ConnectionOrigin::Local => Ok("local"),
        ConnectionOrigin::Remote { .. } => Ok("remote"),
        ConnectionOrigin::Peer { .. } => Err("peer_scope".to_owned()),
    }
}

pub(super) async fn dispatch(
    d: &Dispatcher,
    origin: &ConnectionOrigin,
    name: RequestName,
    request: StructuredRequest,
    stream: Option<ClientStream>,
) -> Response {
    match request {
        StructuredRequest::Attach { harness_id } => {
            let sink = match stream {
                Some(ClientStream::Structured(sink)) => sink,
                Some(_) => return Err(format!("{name} needs a structured stream")),
                None => return Err(missing_stream(name)),
            };
            structured_harness(d, &harness_id)?;
            let attach_id = d.structured_stream.attach(&harness_id, sink);
            json(&StructuredAttached { attach_id })
        }
        StructuredRequest::Detach {
            harness_id,
            attach_id,
        } => {
            reject_stream(name, stream.as_ref())?;
            d.structured_stream.detach(&harness_id, attach_id);
            json(&())
        }
        StructuredRequest::Permissions { harness_id } => {
            reject_stream(name, stream.as_ref())?;
            structured_harness(d, &harness_id)?;
            json(&d.structured.pending(&harness_id))
        }
        StructuredRequest::PermissionAnswer {
            harness_id,
            request_id,
            outcome,
        } => {
            reject_stream(name, stream.as_ref())?;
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
            reject_stream(name, stream.as_ref())?;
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
        StructuredRequest::SetConfigOption {
            harness_id,
            config_id,
            value,
        } => {
            reject_stream(name, stream.as_ref())?;
            structured_harness(d, &harness_id)?;
            let runner = std::sync::Arc::clone(&d.harness_runner);
            blocking(move || {
                runner
                    .structured_set_config_option(&harness_id, &config_id, &value)
                    .map_err(|e| match e {
                        SetConfigError::Owned => {
                            "owned_option: the agent is set on the harness record".to_owned()
                        }
                        SetConfigError::Rejected(message) => format!("rejected: {message}"),
                        SetConfigError::Failed(e) if runner.structured_live(&harness_id) => {
                            format!("send_failed: {e}")
                        }
                        SetConfigError::NoSession | SetConfigError::Failed(_) => {
                            "not_running: the structured session is not running".to_owned()
                        }
                    })
            })
            .await?;
            json(&())
        }
        StructuredRequest::FolderTrust { harness_id } => {
            reject_stream(name, stream.as_ref())?;
            structured_harness(d, &harness_id)?;
            let runner = std::sync::Arc::clone(&d.harness_runner);
            // Blocking: it reads the folder.
            let report = blocking(move || {
                runner
                    .structured_folder_trust(&harness_id)
                    .map_err(|e: TrustError| e.to_string())
            })
            .await?;
            json(&report)
        }
        StructuredRequest::FolderTrustAccept { harness_id, token } => {
            reject_stream(name, stream.as_ref())?;
            structured_harness(d, &harness_id)?;
            let runner = std::sync::Arc::clone(&d.harness_runner);
            let origin = origin_label(origin)?;
            blocking(move || {
                runner
                    .structured_folder_trust_accept(&harness_id, &token, origin)
                    .map_err(|e: TrustError| e.to_string())
            })
            .await?;
            json(&())
        }
        StructuredRequest::TrustedFolders => {
            reject_stream(name, stream.as_ref())?;
            let remote = origin_label(origin)? == "remote";
            let db = std::sync::Arc::clone(&d.db);
            let root = d.workspaces.root().map(std::path::Path::to_path_buf);
            // Blocking: sqlite, and the disk for a remote client's scope.
            let folders =
                blocking(move || trusted_folders::list(&db, root.as_deref(), remote)).await?;
            json(&folders)
        }
        StructuredRequest::TrustedFolderRemove { key } => {
            reject_stream(name, stream.as_ref())?;
            let origin = origin_label(origin)?;
            let db = std::sync::Arc::clone(&d.db);
            let root = d.workspaces.root().map(std::path::Path::to_path_buf);
            blocking(move || {
                trusted_folders::remove(&db, root.as_deref(), origin == "remote", &key)?;
                tracing::info!(origin, "structured: folder trust removed");
                Ok(())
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
        StructuredRequest::PermissionAnswer { .. }
        | StructuredRequest::CancelTurn { .. }
        | StructuredRequest::SetConfigOption { .. }
        // Both read the folder from disk, and an accept starts the session.
        | StructuredRequest::FolderTrust { .. }
        | StructuredRequest::FolderTrustAccept { .. }
        // Sqlite, and the disk for a remote client's scope.
        | StructuredRequest::TrustedFolders
        | StructuredRequest::TrustedFolderRemove { .. } => true,
        // Attach and detach only take the stream's own mutex; nothing awaits.
        StructuredRequest::Permissions { .. }
        | StructuredRequest::Attach { .. }
        | StructuredRequest::Detach { .. } => false,
    }
}
