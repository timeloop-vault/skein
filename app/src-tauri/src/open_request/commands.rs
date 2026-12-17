//! The Tauri commands of the open-request door.

use tauri::{AppHandle, Url};

use super::link::{LinkAction, configured_schemes, link_action};
use super::resolve::OpenTarget;
use super::slot::{Pending, take_pending};
use super::take::{fetch_rooms, resolve_link, resolve_taken};
use crate::daemon_conn::DaemonSet;

/// Take (clearing) the pending request and resolve it against the
/// stored rooms. `None` when nothing is pending — a second poke for a
/// request the first one already took.
#[tauri::command]
pub async fn open_request_take(
    set: tauri::State<'_, DaemonSet>,
) -> Result<Option<OpenTarget>, String> {
    // Take first, then fetch only for a path (the room-link and empty
    // cases never look at the rooms): a request arriving between a peek
    // and the take would otherwise meet an empty list. A failed fetch
    // is restored inside `resolve_taken`.
    let taken = take_pending();
    let local_daemon = set.local().daemon_id();
    let rooms = if matches!(taken, Some(Pending::Path(_))) {
        fetch_rooms(&set).await
    } else {
        Ok(Vec::new())
    };
    tauri::async_runtime::spawn_blocking(move || resolve_taken(taken, local_daemon, || rooms))
        .await
        .map_err(|e| e.to_string())?
}

/// The URL schemes this build answers to (#813), so the terminal can open
/// its own links itself instead of deferring to a CLI that never will.
#[tauri::command]
#[allow(clippy::needless_pass_by_value)]
pub fn open_request_link_schemes(app: AppHandle) -> Vec<String> {
    configured_schemes(app.config())
}

/// Resolve one of this build's own links on behalf of the webview (#821),
/// instead of handing it to the OS opener.
#[tauri::command]
pub async fn open_request_resolve_link(
    app: AppHandle,
    set: tauri::State<'_, DaemonSet>,
    url: String,
) -> Result<Option<OpenTarget>, String> {
    let schemes = configured_schemes(app.config());
    let needs_rooms = Url::parse(&url)
        .ok()
        .and_then(|parsed| link_action(&parsed, &schemes))
        .is_some_and(|a| matches!(a, LinkAction::Open(_)));
    let local_daemon = set.local().daemon_id();
    let rooms = if needs_rooms {
        fetch_rooms(&set).await
    } else {
        Ok(Vec::new())
    };
    tauri::async_runtime::spawn_blocking(move || {
        resolve_link(&url, &schemes, local_daemon, || rooms)
    })
    .await
    .map_err(|e| e.to_string())?
}
