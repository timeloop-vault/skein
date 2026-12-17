//! The webview's handle on the daemon connection (#800): what state it is
//! in, who is running in it, and stopping, starting and replacing it. All of
//! it goes through the managed [`DaemonSet`], which picks the daemon by id (none
//! is the local one); none of it is a forwarder.

use skein_proto::DaemonStatus;
use std::sync::Arc;

use tauri::{State, Webview};

use crate::daemon_conn::{DaemonSet, DaemonStateEvent};
use crate::setup::MAIN_LABEL;
use crate::socket_link::page_streams::PageStreams;

/// One daemon's current state with the daemon it belongs to (the same value
/// `skein://daemon-state` announces on every change). No `daemon` is the
/// local daemon.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn daemon_state(
    daemons: State<'_, DaemonSet>,
    daemon: Option<String>,
) -> Result<DaemonStateEvent, String> {
    Ok(daemons.resolve(daemon.as_deref())?.state_event())
}

/// The daemon's pid and the harnesses running in it.
#[tauri::command]
pub(crate) async fn daemon_status(
    daemons: State<'_, DaemonSet>,
    daemon: Option<String>,
) -> Result<DaemonStatus, String> {
    daemons.resolve(daemon.as_deref())?.status().await
}

/// Stops the local daemon for good (update install, quit) and returns what
/// was running. `reason` is shown in the `stopped` state.
#[tauri::command]
pub(crate) async fn daemon_stop(
    daemons: State<'_, DaemonSet>,
    reason: String,
    daemon: Option<String>,
) -> Result<DaemonStatus, String> {
    daemons.resolve(daemon.as_deref())?.stop(&reason).await
}

/// Connects (starting skeind, for the local daemon) from `stopped`, `failed`
/// or `mismatch`.
#[tauri::command]
pub(crate) async fn daemon_start(
    daemons: State<'_, DaemonSet>,
    daemon: Option<String>,
) -> Result<DaemonStateEvent, String> {
    let supervisor = daemons.resolve(daemon.as_deref())?;
    Ok(supervisor.event_for(supervisor.start().await))
}

/// Replaces the running local daemon with this app's own.
#[tauri::command]
pub(crate) async fn daemon_restart(
    daemons: State<'_, DaemonSet>,
    daemon: Option<String>,
) -> Result<DaemonStateEvent, String> {
    let supervisor = daemons.resolve(daemon.as_deref())?;
    supervisor.require_local()?;
    Ok(supervisor.event_for(supervisor.restart().await))
}

/// Starts a new page generation for the main window and closes the daemon
/// streams every older page left behind (#902, #933). The page calls it once
/// at boot, before it opens any stream of its own, and passes the returned
/// generation to every stream command as `pageGen`, so a stream an old page's
/// late command opens after this reset is closed on registration too.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn page_streams_reset(webview: Webview, streams: State<'_, Arc<PageStreams>>) -> u64 {
    let (closed, generation) = reset_for(webview.label(), &streams);
    if closed > 0 {
        tracing::info!(
            closed,
            "page boot: closed the previous page's daemon streams"
        );
    }
    generation
}

/// The label rule: only the main window's streams are reset, and only by the
/// main window. The control-center pop-out shares the bundle and must never
/// close them; it gets the current generation back and closes nothing.
/// Returns how many streams were closed and the page generation.
pub(crate) fn reset_for(label: &str, streams: &PageStreams) -> (usize, u64) {
    if label == MAIN_LABEL {
        streams.reset()
    } else {
        (0, streams.generation())
    }
}

#[cfg(test)]
mod tests {
    use super::reset_for;
    use crate::setup::MAIN_LABEL;
    use crate::socket_link::page_streams::PageStreams;
    use crate::socket_link::page_streams::tests::{pending_task, pending_task_for};
    use std::sync::atomic::Ordering;

    #[tokio::test]
    async fn reset_for_the_main_window_closes_older_streams_and_returns_the_new_generation() {
        let streams = PageStreams::default();
        let tasks: Vec<_> = (0..2).map(|_| pending_task(&streams)).collect();

        assert_eq!(reset_for(MAIN_LABEL, &streams), (2, 1));

        for (task, dropped) in tasks {
            assert!(task.await.expect_err("aborted").is_cancelled());
            assert!(dropped.load(Ordering::SeqCst));
        }
        let (late, _dropped) = pending_task_for(&streams, Some(0));
        assert!(late.await.expect_err("aborted").is_cancelled());
        assert_eq!(reset_for(MAIN_LABEL, &streams), (0, 2));
    }

    #[tokio::test]
    async fn reset_for_another_window_leaves_the_streams_running() {
        let streams = PageStreams::default();
        let (task, dropped) = pending_task(&streams);

        // The pop-out's label (setup::window::CONTROL_CENTER_LABEL, not re-exported).
        assert_eq!(reset_for("control-center", &streams), (0, 0));
        assert_eq!(reset_for("some-other-window", &streams), (0, 0));
        tokio::task::yield_now().await;

        assert!(!task.is_finished());
        assert!(!dropped.load(Ordering::SeqCst));
        assert_eq!(reset_for(MAIN_LABEL, &streams), (1, 1));
        assert_eq!(
            reset_for("control-center", &streams),
            (0, 1),
            "it reports the current generation"
        );
    }
}
