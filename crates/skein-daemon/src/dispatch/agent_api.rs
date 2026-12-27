//! The agent-API group (#794): the bind status, the mailbox summaries and
//! the frontend's answer to a daemon-to-client request (#328). `Status` and
//! `RequestComplete` are plain functions in the app and never await, so they
//! complete under `DaemonLink::request_now`.

use skein_proto::Response;
use skein_proto::request::AgentApiRequest;

use super::{Dispatcher, blocking, json};
use crate::agent_api::verbs;
use crate::peer_mail::PeerDirectory;

pub(super) async fn dispatch(d: &Dispatcher, request: AgentApiRequest) -> Response {
    match request {
        AgentApiRequest::Status => json(&d.agent_endpoint.snapshot()),
        AgentApiRequest::MailUnread {
            room_id,
            harness_id,
        } => {
            let db = d.db.clone();
            let peers = PeerDirectory::new(d.peer_links.clone(), d.devices.clone());
            json(
                &blocking(move || {
                    verbs::unread_mail_impl(&db, &room_id, &harness_id, &|daemon_id| {
                        peers.badge_name(daemon_id)
                    })
                    .map(verbs::MailUnread::for_badge)
                })
                .await?,
            )
        }
        AgentApiRequest::MailLastStatusByRoom => {
            let db = d.db.clone();
            json(&blocking(move || verbs::last_status_by_room_impl(&db)).await?)
        }
        AgentApiRequest::RequestComplete { id, ok, error } => {
            let state = d
                .agent_api
                .as_ref()
                .ok_or_else(|| "the agent API is not running".to_owned())?;
            let result = match error {
                Some(e) => Err(e),
                None => Ok(ok.unwrap_or(serde_json::Value::Null)),
            };
            json(&state.complete_request(&id, result)?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &AgentApiRequest) -> bool {
    match request {
        AgentApiRequest::MailUnread { .. } | AgentApiRequest::MailLastStatusByRoom => true,
        AgentApiRequest::Status | AgentApiRequest::RequestComplete { .. } => false,
    }
}
