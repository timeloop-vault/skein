//! The peer group (#1107): what a peer daemon asks over a link. Only a
//! `ConnectionOrigin::Peer` request reaches it (`peer_scope` refuses the rest
//! with `peer_only`). `mailDeliver` and the four listing commands are handled;
//! every other command is refused `not_implemented`.

use std::sync::Arc;

use skein_proto::request::PeerRequest;
use skein_proto::{Reply, Response};

use super::context::ConnectionOrigin;
use super::{Dispatcher, blocking};
use crate::agent_api::AgentApiState;
use crate::agent_api::http::mail_context;
use crate::peer_mail::{Delivery, Origin, PeerDirectory, receive};
use crate::peer_rooms::serve;

fn failed(error: &str) -> String {
    tracing::warn!(%error, "peer mail: delivery failed");
    "internal".to_owned()
}

/// Blocking.
fn deliver(
    state: &AgentApiState,
    directory: &PeerDirectory,
    daemon_id: &str,
    delivery: Delivery<'_>,
) -> Response {
    let label = directory
        .label(daemon_id)
        .map_err(|e| failed(&e))?
        .unwrap_or_else(|| daemon_id.to_owned());
    let delivered = receive(
        &state.db,
        &mail_context(state),
        Origin {
            daemon_id,
            label: &label,
        },
        delivery,
        &|room_id, harness_id| state.notify_mail_changed(room_id, harness_id),
    )?;
    serde_json::to_value(delivered)
        .map(Reply::Json)
        .map_err(|e| failed(&e.to_string()))
}

/// No wildcard: a new command has to decide.
pub(super) async fn dispatch(
    d: &Dispatcher,
    origin: &ConnectionOrigin,
    request: PeerRequest,
) -> Response {
    let ConnectionOrigin::Peer { peer_daemon_id, .. } = origin else {
        return Err("peer_only".to_owned());
    };
    match request {
        PeerRequest::MailDeliver {
            message_id,
            from,
            to,
            body,
            sent_ms,
        } => {
            // Without the agent API (its bind failed) nothing here could read
            // mail yet; `internal` keeps the message queued at the sender.
            let state = d.agent_api.clone().ok_or_else(|| "internal".to_owned())?;
            let directory = PeerDirectory::new(Arc::clone(&d.peer_links), d.devices.clone());
            let daemon_id = peer_daemon_id.clone();
            // The outer error is the task's own; the inner one is the code.
            blocking(move || {
                Ok(deliver(
                    &state,
                    &directory,
                    &daemon_id,
                    Delivery {
                        message_id: &message_id,
                        from: &from,
                        to: &to,
                        body: &body,
                        sent_ms,
                    },
                ))
            })
            .await
            .unwrap_or_else(|error| Err(failed(&error)))
        }
        request @ (PeerRequest::ListRooms {}
        | PeerRequest::GetRoom { .. }
        | PeerRequest::ListHarnesses { .. }
        | PeerRequest::FindRoomsForPath { .. }) => {
            let state = d.agent_api.clone().ok_or_else(|| "internal".to_owned())?;
            let daemon_id = peer_daemon_id.clone();
            blocking(move || Ok(serve::answer(&state, &daemon_id, &request)))
                .await
                .unwrap_or_else(|error| {
                    tracing::warn!(%error, "peer listing: task failed");
                    Err("internal".to_owned())
                })
        }
        PeerRequest::CreateRoom { .. }
        | PeerRequest::CloseRoom { .. }
        | PeerRequest::OpenHarness { .. }
        | PeerRequest::CloseHarness { .. } => Err("not_implemented".to_owned()),
    }
}

/// Whether `request` can await anything that yields (#920). `true` for every
/// command: the handlers use the blocking pool. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &PeerRequest) -> bool {
    match request {
        PeerRequest::MailDeliver { .. }
        | PeerRequest::ListRooms {}
        | PeerRequest::GetRoom { .. }
        | PeerRequest::ListHarnesses { .. }
        | PeerRequest::FindRoomsForPath { .. }
        | PeerRequest::CreateRoom { .. }
        | PeerRequest::CloseRoom { .. }
        | PeerRequest::OpenHarness { .. }
        | PeerRequest::CloseHarness { .. } => true,
    }
}
