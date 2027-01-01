//! The paired-devices commands (#988). Forwarders to the daemon's dispatcher;
//! the logic is in `skein-daemon`'s `dispatch/devices.rs`.

use skein_proto::Request;
use skein_proto::request::DevicesRequest;

use super::link::{DaemonArg, call_json};

/// Opens a pairing (a `PairingOpened`); the daemon allows it only on its local
/// socket. The reply holds a SECRET one-time code: never log it.
#[tauri::command]
pub(crate) async fn devices_open_pairing(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        Request::Devices(DevicesRequest::OpenPairing {
            name: None,
            expires_in_secs: None,
        }),
    )
    .await
}

/// The devices paired with a daemon (a `DeviceList`).
#[tauri::command]
pub(crate) async fn devices_list(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::Devices(DevicesRequest::List)).await
}

/// Revokes one paired device. Refused `unknown_device` for an id the daemon
/// does not know. Revoking the device this app uses closes this app's own
/// connection to that host, which then reads as refused (revoked).
#[tauri::command]
pub(crate) async fn devices_revoke(
    daemon: DaemonArg,
    device_id: String,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        Request::Devices(DevicesRequest::Revoke { device_id }),
    )
    .await
}
