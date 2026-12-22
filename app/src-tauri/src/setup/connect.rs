//! Connects the app to `skeind` (#800): manages the daemon set every
//! command forwards through, the agent-call state, and starts the
//! first connect.

use std::sync::Arc;
use std::time::Duration;

use tauri::Manager;

use crate::daemon_conn::{self, DaemonSet, DaemonState};
use crate::socket_calls::SocketAgentCalls;
use crate::socket_link::page_streams::PageStreams;

/// How long setup waits for the first connect. The daemon is normally up well
/// inside a second; waiting keeps the webview from booting before the link
/// works and showing a load-failure card. Past it, setup goes on and the
/// connect continues in the background; the webview shows the state.
const SETTLE_WAIT: Duration = Duration::from_secs(10);

/// Manages the daemon set (with the local daemon), the page's stream
/// registry and `SocketAgentCalls`, starts the local daemon's
/// `connect_or_start` and waits for it to settle for at most [`SETTLE_WAIT`].
/// Never fails: a missing, slow or mismatched daemon is a state, not an error.
pub(super) fn daemon(app: &tauri::App) {
    let calls = SocketAgentCalls::new();
    app.manage(calls.clone());
    // One registry for the page, whatever number of daemons it talks to.
    let page_streams = Arc::new(PageStreams::default());
    // The page-load hook in lib.rs closes the page's streams through this.
    app.manage(Arc::clone(&page_streams));
    let (supervisor, _link) = daemon_conn::for_app(app.handle(), calls, page_streams);
    app.manage(DaemonSet::new(supervisor.clone()));

    let logged = supervisor.clone();
    let (settled, wait) = std::sync::mpsc::channel::<DaemonState>();
    tauri::async_runtime::spawn(async move {
        let state = supervisor.connect_or_start().await;
        // Setup may have stopped waiting; nobody to tell then.
        let _ = settled.send(state);
    });
    if let Ok(state) = wait.recv_timeout(SETTLE_WAIT) {
        tracing::info!(
            daemon = %logged.log_id(),
            local = logged.is_local(),
            ?state,
            "daemon connection settled"
        );
    } else {
        tracing::warn!(
            daemon = %logged.log_id(),
            local = logged.is_local(),
            "the daemon connection did not settle within {} s; continuing",
            SETTLE_WAIT.as_secs()
        );
    }
}
