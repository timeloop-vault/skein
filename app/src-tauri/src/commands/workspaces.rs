//! The workspace commands (#990): forwarders to the daemon's `workspaces`
//! request group (the host's workspace root: its checkouts and sub-folders).

use skein_proto::Request;
use skein_proto::request::WorkspacesRequest;

use super::link::{DaemonArg, call_json};

fn workspaces(request: WorkspacesRequest) -> Request {
    Request::Workspaces(request)
}

/// The main checkouts under the host's workspace root.
#[tauri::command]
pub async fn workspaces_list(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, workspaces(WorkspacesRequest::List)).await
}

/// The sub-folders of `path`, which must lie inside the workspace root.
#[tauri::command]
pub async fn workspaces_browse(
    path: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(&daemon, workspaces(WorkspacesRequest::Browse { path })).await
}
