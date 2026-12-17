//! The Tauri boundary for the design surface (#433): the preview base
//! URL, the list of previewable entries, and the reload watcher. Forwarders
//! to the daemon's dispatcher (#794); the folder always comes from the
//! database by room id, never from the frontend, and the logic is in
//! `skein-daemon`'s `dispatch/design.rs`.

use skein_daemon::dispatch::ClientStream;
use skein_proto::Request;
use skein_proto::request::DesignRequest;
use tauri::ipc::Channel;

use crate::commands::link::{DaemonArg, call_json, call_json_stream};
use crate::tauri_stream_sink::TauriChannelSink;

fn design(request: DesignRequest) -> Request {
    Request::Design(request)
}

#[tauri::command]
pub async fn design_preview_base(
    room_id: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(&daemon, design(DesignRequest::PreviewBase { room_id })).await
}

#[tauri::command]
pub async fn design_list_entries(
    room_id: String,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(&daemon, design(DesignRequest::ListEntries { room_id })).await
}

#[tauri::command]
pub async fn design_watch_start(
    room_id: String,
    on_change: Channel<()>,
    page_gen: Option<u64>,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let sink = ClientStream::Unit(Box::new(TauriChannelSink::new(on_change)));
    call_json_stream(
        &daemon,
        design(DesignRequest::WatchStart { room_id }),
        sink,
        page_gen,
    )
    .await
}
