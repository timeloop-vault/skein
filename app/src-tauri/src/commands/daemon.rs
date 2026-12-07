//! The webview's handle on the daemon connection (#800): what state it is
//! in, who is running in it, and stopping, starting and replacing it. All of
//! it goes through the managed [`Supervisor`]; none of it is a forwarder.

use skein_proto::DaemonStatus;
use tauri::State;

use crate::daemon_conn::{DaemonState, Supervisor};

/// The connection's current state (the same value `skein://daemon-state`
/// announces on every change).
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn daemon_state(supervisor: State<'_, Supervisor>) -> DaemonState {
    supervisor.state()
}

/// The daemon's pid and the harnesses running in it.
#[tauri::command]
pub(crate) async fn daemon_status(
    supervisor: State<'_, Supervisor>,
) -> Result<DaemonStatus, String> {
    supervisor.status().await
}

/// Stops the daemon for good (update install, quit) and returns what was
/// running. `reason` is shown in the `stopped` state.
#[tauri::command]
pub(crate) async fn daemon_stop(
    supervisor: State<'_, Supervisor>,
    reason: String,
) -> Result<DaemonStatus, String> {
    supervisor.stop(&reason).await
}

/// Connects (starting skeind) from `stopped`, `failed` or `mismatch`.
#[tauri::command]
pub(crate) async fn daemon_start(supervisor: State<'_, Supervisor>) -> Result<DaemonState, String> {
    Ok(supervisor.start().await)
}

/// Replaces the running daemon with this app's own.
#[tauri::command]
pub(crate) async fn daemon_restart(
    supervisor: State<'_, Supervisor>,
) -> Result<DaemonState, String> {
    Ok(supervisor.restart().await)
}
