//! Connects the app to `skeind` (#800): manages the `Link` every command
//! forwards through, the agent-call state and the supervisor, and starts the
//! first connect.

use std::sync::Arc;
use std::time::Duration;

use skein_daemon::transport::DaemonLink;
use tauri::Manager;

use crate::daemon_conn::{self, DaemonState};
use crate::socket_calls::SocketAgentCalls;

/// How long setup waits for the first connect. The daemon is normally up well
/// inside a second; waiting keeps the webview from booting before the link
/// works and showing a load-failure card. Past it, setup goes on and the
/// connect continues in the background; the webview shows the state.
const SETTLE_WAIT: Duration = Duration::from_secs(10);

/// Manages the link, the supervisor and `SocketAgentCalls`, starts
/// `connect_or_start` and waits for it to settle for at most [`SETTLE_WAIT`].
/// Never fails: a missing, slow or mismatched daemon is a state, not an error.
pub(super) fn daemon(app: &tauri::App) {
    let calls = SocketAgentCalls::new();
    app.manage(calls.clone());
    let (supervisor, link) = daemon_conn::for_app(app.handle(), calls);
    let link: Arc<dyn DaemonLink> = link;
    app.manage(link);
    // The page-load hook in lib.rs closes the page's streams through this.
    app.manage(supervisor.page_streams());
    app.manage(supervisor.clone());

    let (settled, wait) = std::sync::mpsc::channel::<DaemonState>();
    tauri::async_runtime::spawn(async move {
        let state = supervisor.connect_or_start().await;
        // Setup may have stopped waiting; nobody to tell then.
        let _ = settled.send(state);
    });
    if let Ok(state) = wait.recv_timeout(SETTLE_WAIT) {
        tracing::info!(?state, "daemon connection settled");
    } else {
        tracing::warn!(
            "the daemon connection did not settle within {} s; continuing",
            SETTLE_WAIT.as_secs()
        );
    }
}
