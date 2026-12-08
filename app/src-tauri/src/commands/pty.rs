//! The PTY commands: write, resize and the opencode scan. Spawning and
//! killing belong to the daemon's `HarnessRunner` (#731). Forwarders to the
//! daemon's dispatcher (#794); the logic lives in `skein-daemon`'s
//! `dispatch/pty.rs`.

use skein_proto::Request;
use skein_proto::request::PtyRequest;

use super::link::{Link, call_json, send_ordered};

fn pty(request: PtyRequest) -> Request {
    Request::Pty(request)
}

/// Forward stdin bytes to the child. `data` is the raw string xterm.js
/// gives us from `term.onData`.
///
/// Deliberately sync (#171): the main thread queues the frames in call
/// order, so keystrokes to a PTY stay FIFO. Non-blocking since #907: it
/// returns once the frame is queued, because waiting on the reply could
/// deadlock the main thread on macOS.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn pty_write(
    id: String,
    data: String,
    attach_id: Option<u64>,
    link: tauri::State<'_, Link>,
) {
    let request = PtyRequest::Write {
        id,
        data,
        attach_id,
    };
    let t0 = std::time::Instant::now();
    send_ordered(&link, pty(request), "pty_write");
    crate::perf_spans::PTY_WRITE.record(t0.elapsed());
}

// Deliberately sync (#171, #907): same queue-in-call-order, never-wait
// reasoning as `pty_write`.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn pty_resize(
    id: String,
    rows: u16,
    cols: u16,
    attach_id: Option<u64>,
    link: tauri::State<'_, Link>,
) {
    let request = PtyRequest::Resize {
        id,
        rows,
        cols,
        attach_id,
    };
    send_ordered(&link, pty(request), "pty_resize");
}

/// Ask the daemon for a full redraw frame for one viewer (#808). Returns
/// null at once; the reply (`false` for an unknown PTY, a raw-mode PTY or
/// an unknown viewer) is not waited for.
///
/// Deliberately sync (#171, #907): same queue-in-call-order, never-wait
/// reasoning as `pty_write`.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn pty_request_redraw(id: String, attach_id: u64, link: tauri::State<'_, Link>) {
    send_ordered(
        &link,
        pty(PtyRequest::RequestRedraw { id, attach_id }),
        "pty_request_redraw",
    );
}

/// Look for an opencode TUI among the descendants of one PTY's child and
/// report the session id and port from its argv (#517). Unknown PTY, or
/// none found, is `Ok(None)`. No caching: the frontend decides when to ask.
/// Async because the process scan takes tens of milliseconds.
#[tauri::command]
pub(crate) async fn pty_scan_opencode(
    id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, pty(PtyRequest::ScanOpencode { id })).await
}
