//! The accept-connections commands (#1210). Forwarders to the daemon's
//! dispatcher; the logic is in `skein-daemon`'s `dispatch/accept.rs`.

use skein_proto::Request;
use skein_proto::request::AcceptRequest;

use super::link::{DaemonArg, call_json};

/// The setting and where the listener stands (an `AcceptStatus`).
#[tauri::command]
pub(crate) async fn accept_status(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Accept(AcceptRequest::Status)).await
}

/// Changes the setting and answers the new `AcceptStatus`. An absent argument
/// is unchanged; an empty `workspace_root` clears it.
#[tauri::command]
pub(crate) async fn accept_set(
    daemon: DaemonArg,
    enabled: Option<bool>,
    address: Option<String>,
    port: Option<u16>,
    workspace_root: Option<String>,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        Request::Accept(AcceptRequest::Set {
            enabled,
            address,
            port,
            workspace_root,
        }),
    )
    .await
}

/// This computer's addresses and the daemon's program (an `AcceptLocalInfo`).
#[tauri::command]
pub(crate) async fn accept_local_info(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Accept(AcceptRequest::LocalInfo)).await
}
