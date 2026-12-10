//! The webview's handle on the daemon connection (#800): what state it is
//! in, who is running in it, and stopping, starting and replacing it. All of
//! it goes through the managed [`Supervisor`]; none of it is a forwarder.

use skein_proto::DaemonStatus;
use std::sync::Arc;

use tauri::{State, Webview};

use crate::daemon_conn::{DaemonState, Supervisor};
use crate::setup::MAIN_LABEL;
use crate::socket_link::page_streams::PageStreams;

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

/// Closes the daemon streams the main window's previous page left behind
/// (#902). The page calls it once at boot, before it opens any stream of its
/// own, so a reload never reaches the new page's forwarders.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn page_streams_reset(webview: Webview, streams: State<'_, Arc<PageStreams>>) -> usize {
    let closed = reset_for(webview.label(), &streams);
    if closed > 0 {
        tracing::info!(
            closed,
            "page boot: closed the previous page's daemon streams"
        );
    }
    closed
}

/// The label rule: only the main window's streams are reset, and only by the
/// main window. The control-center pop-out shares the bundle and must never
/// close them.
pub(crate) fn reset_for(label: &str, streams: &PageStreams) -> usize {
    if label == MAIN_LABEL {
        streams.close_all()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::reset_for;
    use crate::setup::MAIN_LABEL;
    use crate::socket_link::page_streams::PageStreams;
    use crate::socket_link::page_streams::tests::pending_task;
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn reset_for_the_main_window_closes_the_registered_streams() {
        let streams = PageStreams::default();
        let tasks: Vec<_> = (0..2).map(|_| pending_task(&streams)).collect();

        assert_eq!(reset_for(MAIN_LABEL, &streams), 2);

        for (task, dropped) in tasks {
            assert!(task.await.expect_err("aborted").is_cancelled());
            assert!(dropped.load(Ordering::SeqCst));
        }
    }

    #[tokio::test]
    async fn reset_for_another_window_leaves_the_streams_running() {
        let streams = PageStreams::default();
        let (task, dropped) = pending_task(&streams);

        // The pop-out's label (setup::window::CONTROL_CENTER_LABEL, not re-exported).
        assert_eq!(reset_for("control-center", &streams), 0);
        assert_eq!(reset_for("some-other-window", &streams), 0);
        tokio::task::yield_now().await;

        assert!(!task.is_finished());
        assert!(!dropped.load(Ordering::SeqCst));
        assert_eq!(streams.close_all(), 1);
    }
}
