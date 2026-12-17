//! The Tauri boundary — commands the frontend calls directly, as
//! opposed to the HTTP/MCP surface an agent calls.
//!
//! The frontend never calls the review API itself; it has the Tauri
//! commands from #212 for that. `agent_api_status` says whether the
//! server came up, so a failed bind is visible rather than showing as
//! an agent that mysteriously has no tools (#176). `mail_unread`
//! (#329) is the same idea for the mailbox badge: a read-only summary
//! a harness tab polls, never marking anything read — only
//! `read_messages`, over the agent-facing surface, does that.
//!
//! Forwarders to the daemon's dispatcher (#794); the logic is in
//! `skein-daemon`'s `dispatch/agent_api.rs`. All forward with `call_json`.

use skein_proto::Request;
use skein_proto::request::AgentApiRequest;

use crate::commands::link::{DaemonArg, Link, call_json};

fn api(request: AgentApiRequest) -> Request {
    Request::AgentApi(request)
}

#[tauri::command]
pub async fn agent_api_status(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, api(AgentApiRequest::Status)).await
}

/// How much unread mail a harness has, and who it's from (#329).
#[tauri::command]
pub async fn mail_unread(
    room_id: String,
    harness_id: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let request = AgentApiRequest::MailUnread {
        room_id,
        harness_id,
    };
    call_json(&daemon, api(request)).await
}

/// The newest `status:` message each room has sent, one entry per room
/// that has sent any. Read-only; the frontend refreshes it on
/// `skein://mail-changed`.
#[tauri::command]
pub async fn mail_last_status_by_room(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, api(AgentApiRequest::MailLastStatusByRoom)).await
}

/// The frontend's answer to a `skein://agent-request` it received
/// (#328). `error` wins over `ok` when both are somehow present — an
/// error is the frontend actively saying something went wrong, and
/// that must not be masked by whatever placeholder `ok` value came
/// along with it. `ok: None` with no `error` completes with `null`,
/// for requests whose answer is "done", not a value.
///
/// A request that reached this client over the daemon's socket (#797) is
/// waiting in `SocketAgentCalls`: it is answered there, by the same rule
/// (`socket_calls::completion`). Any other id goes over the link.
///
/// `daemon` is the id the request event named (#985): the call is looked up
/// among that daemon's, and a request not found goes over that daemon's link.
/// Without it the answer is for the local daemon.
#[tauri::command]
pub async fn agent_request_complete(
    id: String,
    ok: Option<serde_json::Value>,
    error: Option<String>,
    daemon: Option<String>,
    daemons: tauri::State<'_, crate::daemon_conn::DaemonSet>,
    calls: tauri::State<'_, crate::socket_calls::SocketAgentCalls>,
) -> Result<serde_json::Value, String> {
    // The pending call comes first: it needs no set resolution when the id is
    // given, and a daemon that reconnected under a new id would otherwise fail
    // to resolve and leave the call unanswered until it times out. The id the
    // local daemon's calls are filed under is the one it answered its hello with.
    let daemon_id = match daemon.as_deref() {
        Some(named) => Some(named.to_owned()),
        None => daemons.resolve(None)?.daemon_id(),
    };
    if let Some(daemon_id) = daemon_id
        && let Some(call) = calls.take(&daemon_id, &id)
    {
        call.reply(crate::socket_calls::completion(ok, error));
        return Ok(serde_json::Value::Null);
    }
    let link: Link = daemons.resolve(daemon.as_deref())?.link();
    call_json(
        &link,
        api(AgentApiRequest::RequestComplete { id, ok, error }),
    )
    .await
}
