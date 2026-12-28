//! The structured-mode group (#937): the open permission dialogs and
//! `AskUserQuestion` questions (#1169) of a structured Claude harness,
//! answering one, and stopping the turn. Errors read `<code>: <sentence>` so a
//! client can branch on the code. The local client and a paired device may
//! send these; a peer daemon may not (`peer_scope`), and nothing here is an
//! agent verb: an agent must never answer its own dialog or question. `attach`
//! (#938) is the one command that takes a stream: the harness's update stream.
//! The list of trusted folders and its removal (#1134) are in
//! `trusted_folders`.

use std::collections::HashSet;

use skein_proto::request::StructuredRequest;
use skein_proto::structured::{PendingQuestion, PermissionAnswer, StructuredAttached};
use skein_proto::{RequestName, Response};

use super::remote_scope::RemoteScope;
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

/// Every open question on this daemon. A remote client is shown those whose
/// room's folder is in its scope (`remote_scope`); a room that is gone or has
/// no folder is not.
async fn every_question(d: &Dispatcher, remote: bool) -> Result<Vec<PendingQuestion>, String> {
    let mut questions = d.questions.pending_all();
    if !remote || questions.is_empty() {
        return Ok(questions);
    }
    let db = std::sync::Arc::clone(&d.db);
    let root = d.workspaces.root().map(std::path::Path::to_path_buf);
    // Blocking: sqlite, and the disk for the scope.
    blocking(move || {
        let scope = RemoteScope::load(&db, root.as_deref())?;
        let rooms: HashSet<&str> = questions.iter().map(|q| q.room_id.as_str()).collect();
        let mut reached = HashSet::new();
        for room_id in rooms {
            if let Some(cwd) = db.room_by_id(room_id)?.and_then(|r| r.cwd)
                && scope.check_scoped(&cwd).is_ok()
            {
                reached.insert(room_id.to_owned());
            }
        }
        questions.retain(|q| reached.contains(&q.room_id));
        Ok(questions)
    })
    .await
}

/// `local` or `remote`: `peer_scope` has refused a peer daemon already.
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
        StructuredRequest::Questions { harness_id } => {
            reject_stream(name, stream.as_ref())?;
            let Some(harness_id) = harness_id else {
                return json(&every_question(d, origin_label(origin)? == "remote").await?);
            };
            structured_harness(d, &harness_id)?;
            json(&d.questions.pending(&harness_id))
        }
        StructuredRequest::QuestionAnswer {
            harness_id,
            question_id,
            outcome,
        } => {
            reject_stream(name, stream.as_ref())?;
            structured_harness(d, &harness_id)?;
            let questions = std::sync::Arc::clone(&d.questions);
            // Blocking: the answer is a write to the adapter's pipe.
            blocking(move || {
                questions
                    .answer(&harness_id, &question_id, outcome)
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
        | StructuredRequest::QuestionAnswer { .. }
        | StructuredRequest::CancelTurn { .. }
        | StructuredRequest::SetConfigOption { .. }
        // Both read the folder from disk, and an accept starts the session.
        | StructuredRequest::FolderTrust { .. }
        | StructuredRequest::FolderTrustAccept { .. }
        // Sqlite, and the disk for a remote client's scope. The host-wide
        // question list is filtered the same way.
        | StructuredRequest::Questions { harness_id: None }
        | StructuredRequest::TrustedFolders
        | StructuredRequest::TrustedFolderRemove { .. } => true,
        // Attach and detach only take the stream's own mutex; nothing awaits.
        StructuredRequest::Permissions { .. }
        | StructuredRequest::Questions {
            harness_id: Some(_),
        }
        | StructuredRequest::Attach { .. }
        | StructuredRequest::Detach { .. } => false,
    }
}
