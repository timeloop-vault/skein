//! The commands over the daemon's `HarnessRunner` (#731): the client asks
//! for a harness to be running and attaches its terminal; it does not spawn
//! or kill anything itself. Forwarders to the daemon's dispatcher (#794); the
//! logic lives in `skein-daemon`'s `dispatch/runner.rs`.

use skein_daemon::dispatch::ClientStream;
use skein_proto::Request;
use skein_proto::request::RunnerRequest;
use skein_proto::rooms::LaunchMode;
use tauri::ipc::Channel;

use super::link::{Link, call_json, call_json_stream, now_json};
use crate::tauri_stream_sink::TauriChannelSink;

fn runner(request: RunnerRequest) -> Request {
    Request::Runner(request)
}

/// Make sure the harness has a process, spawning one from its stored record
/// when it has none, and attach `on_event` as its terminal output.
///
/// Async + `spawn_blocking` in the daemon: the spawn probes the CLI, may start
/// a sidecar and reads the Claude transcript. The errors are
/// `<code>: <sentence>`.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn harness_ensure_running(
    room_id: String,
    harness_id: String,
    rows: u16,
    cols: u16,
    env_profile: Option<String>,
    expect_cmd: Option<Vec<String>>,
    expect_launch: Option<LaunchMode>,
    run_shell: Option<Vec<String>>,
    on_event: Channel<crate::pty::PtyEvent>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = RunnerRequest::EnsureRunning {
        room_id,
        harness_id,
        rows,
        cols,
        env_profile,
        expect_cmd,
        expect_launch,
        run_shell,
    };
    let stream = ClientStream::Pty(Box::new(TauriChannelSink::new(on_event)));
    call_json_stream(&link, runner(request), stream).await
}

/// Kill the harness's process and forget it. Idempotent; `true` when the
/// runner had it. Blocking (a kill), so off the executor.
#[tauri::command]
pub(crate) async fn harness_stop(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, runner(RunnerRequest::Stop { harness_id })).await
}

/// The client observed a session id for a harness (#755): the daemon owns the
/// field and writes it under the store lock. `true` when the record changed;
/// `false` for an unknown harness or no change. Blocking (a db write).
#[tauri::command]
pub(crate) async fn harness_session_report(
    room_id: String,
    harness_id: String,
    report: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = RunnerRequest::SessionReport {
        room_id,
        harness_id,
        report,
    };
    call_json(&link, runner(request)).await
}

/// The view went away: clear the terminal's sink. Never kills. `true` when a
/// sink was cleared. With `attach_id` (from `harness_ensure_running`) it only
/// clears that attachment, so a late detach cannot blank a newer view.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn harness_detach(
    harness_id: String,
    attach_id: Option<u64>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = RunnerRequest::Detach {
        harness_id,
        attach_id,
    };
    now_json(&link, runner(request), None)
}
