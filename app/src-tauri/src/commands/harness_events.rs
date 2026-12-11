//! The harness telemetry attach/detach commands: Claude's JSONL tail
//! and opencode's SSE subscription. Forwarders to the daemon's dispatcher
//! (#794); the logic lives in `skein-daemon`'s `dispatch/harness_events.rs`.

use skein_daemon::dispatch::ClientStream;
use skein_daemon::harness_events_claude::ClaudeEvent;
use skein_daemon::harness_events_opencode::OpencodeEvent;
use skein_proto::Request;
use skein_proto::request::HarnessEventsRequest;
use tauri::ipc::Channel;

use super::link::{Link, call_json, call_json_stream};
use crate::tauri_stream_sink::TauriChannelSink;

fn events(request: HarnessEventsRequest) -> Request {
    Request::HarnessEvents(request)
}

/// Start tailing the Claude JSONL session log for a harness. Emits
/// semantic `ClaudeEvent` values over `on_event` whenever the file
/// grows. Epic #50 L2c-1.
///
/// Purely additive: failing to attach (HOME unset, parent dir
/// unwriteable, watcher init failure) just means the harness falls
/// back to the L2a idle heuristic. We surface the error as a string
/// for the frontend to log, but the frontend treats it as soft —
/// notifications keep working from the chunk-based path.
///
/// Async: on first attach the daemon reads the whole existing JSONL
/// file to derive the current phase and backfill actions (#80) before
/// it starts tailing, on its blocking pool (#171).
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn claude_events_attach(
    harness_id: String,
    room_id: String,
    session_id: String,
    cwd: String,
    fresh_process: bool,
    on_event: Channel<ClaudeEvent>,
    page_gen: Option<u64>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessEventsRequest::ClaudeAttach {
        harness_id,
        room_id,
        session_id,
        cwd,
        fresh_process,
    };
    let stream = ClientStream::Claude(Box::new(TauriChannelSink::new(on_event)));
    call_json_stream(&link, events(request), stream, page_gen).await
}

/// The client's tail channel is going away. The runner swaps in its own
/// row-writing adapter when it still has the harness (#731), otherwise the
/// tail is stopped. Async: the swap re-attaches (reads the transcript).
#[tauri::command]
pub(crate) async fn claude_events_detach(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        events(HarnessEventsRequest::ClaudeDetach { harness_id }),
    )
    .await
}

/// Manually trigger the #410 dead-tail recovery check for `harness_id`
/// — the same re-arm-then-check the background supervisor runs every
/// `SUPERVISE_INTERVAL`, but on demand and without its automatic-path
/// backoff. Returns which of `ReattachOutcome`'s three strings applies;
/// the frontend (`reattachClaudeTelemetry` in `harnessEvents.ts`)
/// matches on the exact string.
///
/// Async: a dead tail actually being reattached runs a full `attach_at`'s
/// worth of disk I/O (`scan_history` over the whole transcript), on the
/// daemon's blocking pool.
#[tauri::command]
pub(crate) async fn claude_events_reattach(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        events(HarnessEventsRequest::ClaudeReattach { harness_id }),
    )
    .await
}

/// Start subscribing to opencode's `/event` SSE stream on `127.0.0.1:<port>`.
/// Epic #50 L2c-2.
///
/// Symmetrical with `claude_events_attach`: pass an `on_event` Channel
/// that receives semantic `OpencodeEvent` values. The adapter handles
/// initial-connect race (opencode hasn't bound the port yet) and
/// mid-session disconnects via exponential backoff — see
/// `harness_events_opencode::run_adapter`.
///
/// `async fn` so Tauri runs us on its tokio executor — the manager
/// calls `tokio::spawn` internally to launch the background SSE
/// reader, and that requires a runtime context. The function itself
/// returns immediately; the spawned task lives on until
/// `opencode_events_detach` is called or the manager is dropped.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub(crate) async fn opencode_events_attach(
    harness_id: String,
    room_id: String,
    cwd: String,
    port: u16,
    session_id: Option<String>,
    sidecar_generation: Option<u64>,
    on_event: Channel<OpencodeEvent>,
    page_gen: Option<u64>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessEventsRequest::OpencodeAttach {
        harness_id,
        room_id,
        cwd,
        port,
        session_id,
        sidecar_generation,
    };
    let stream = ClientStream::Opencode(Box::new(TauriChannelSink::new(on_event)));
    call_json_stream(&link, events(request), stream, page_gen).await
}

/// The client's SSE channel is going away; same handling as
/// `claude_events_detach` (#731).
#[tauri::command]
pub(crate) async fn opencode_events_detach(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        events(HarnessEventsRequest::OpencodeDetach { harness_id }),
    )
    .await
}
