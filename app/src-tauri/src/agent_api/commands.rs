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
//! `skein-daemon`'s `dispatch/agent_api.rs`. The two plain `fn`s forward
//! with `now_json`, the async ones with `call_json`.

use skein_proto::Request;
use skein_proto::request::AgentApiRequest;

use crate::commands::link::{Link, call_json, now_json};

fn api(request: AgentApiRequest) -> Request {
    Request::AgentApi(request)
}

#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn agent_api_status(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    now_json(&link, api(AgentApiRequest::Status), None)
}

/// How much unread mail a harness has, and who it's from (#329).
#[tauri::command]
pub async fn mail_unread(
    room_id: String,
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = AgentApiRequest::MailUnread {
        room_id,
        harness_id,
    };
    call_json(&link, api(request)).await
}

/// The newest `status:` message each room has sent, one entry per room
/// that has sent any. Read-only; the frontend refreshes it on
/// `skein://mail-changed`.
#[tauri::command]
pub async fn mail_last_status_by_room(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, api(AgentApiRequest::MailLastStatusByRoom)).await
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
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn agent_request_complete(
    id: String,
    ok: Option<serde_json::Value>,
    error: Option<String>,
    link: tauri::State<'_, Link>,
    calls: tauri::State<'_, crate::socket_calls::SocketAgentCalls>,
) -> Result<serde_json::Value, String> {
    if let Some(call) = calls.take(&id) {
        call.reply(crate::socket_calls::completion(ok, error));
        return Ok(serde_json::Value::Null);
    }
    now_json(
        &link,
        api(AgentApiRequest::RequestComplete { id, ok, error }),
        None,
    )
}
