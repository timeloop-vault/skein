//! The remote-host commands (#987). The Tauri boundary only: the logic is
//! `hosts::service`, and every error is a `HostError` object.

// `State` is taken by value, as Tauri injects it.
#![allow(clippy::needless_pass_by_value)]

use std::sync::Arc;

use tauri::State;

use crate::hosts::app::AppHostService;
use crate::hosts::pair_error::HostError;
use crate::hosts::service::HostView;

type Service<'a> = State<'a, Arc<AppHostService>>;

/// Every paired host, in list order, with its live state. Reads memory only:
/// no keychain, no file.
#[tauri::command]
pub(crate) async fn hosts_list(service: Service<'_>) -> Result<Vec<HostView>, HostError> {
    service.list()
}

/// Pairs with a host using the pairing string `skeind pair` printed, and
/// connects it.
#[tauri::command]
pub(crate) async fn hosts_pair(
    service: Service<'_>,
    address: String,
    port: u32,
    pairing_string: String,
    device_name: String,
) -> Result<HostView, HostError> {
    service
        .pair(&address, port, &pairing_string, &device_name)
        .await
}

/// Connects or disconnects a host; its token stays in the keychain.
#[tauri::command]
pub(crate) async fn hosts_set_enabled(
    service: Service<'_>,
    daemon_id: String,
    enabled: bool,
) -> Result<HostView, HostError> {
    service.set_enabled(&daemon_id, enabled).await
}

/// Turns the "Link daemons" switch of a host on or off.
#[tauri::command]
pub(crate) async fn hosts_set_linked(
    service: Service<'_>,
    daemon_id: String,
    linked: bool,
) -> Result<HostView, HostError> {
    service.set_linked(&daemon_id, linked).await
}

/// Forgets a host and deletes its token.
#[tauri::command]
pub(crate) async fn hosts_remove(service: Service<'_>, daemon_id: String) -> Result<(), HostError> {
    service.remove(&daemon_id).await
}

/// A new connect attempt for a host that is not connected.
#[tauri::command]
pub(crate) async fn hosts_retry(service: Service<'_>, daemon_id: String) -> Result<(), HostError> {
    service.retry(&daemon_id).await
}
