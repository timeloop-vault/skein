//! The daemon-link commands (#1110). Forwarders to the daemon's dispatcher;
//! the logic is in `skein-daemon`'s `dispatch/peers.rs`. What carries a token
//! or changes a dialed link has no command here: `hosts::service` sends it.

use skein_proto::Request;
use skein_proto::request::PeersRequest;

use super::link::{DaemonArg, call_json};

/// The links a daemon dials and the peer credentials it accepts (a
/// `PeerList`).
#[tauri::command]
pub(crate) async fn peers_list(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Peers(PeersRequest::List)).await
}

/// The rooms switch a daemon keeps for one peer. Refused `unknown_daemon`
/// when it has neither a link nor a credential for it.
#[tauri::command]
pub(crate) async fn peers_set_rooms(
    daemon: DaemonArg,
    daemon_id: String,
    allowed: bool,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        Request::Peers(PeersRequest::SetRooms { daemon_id, allowed }),
    )
    .await
}
