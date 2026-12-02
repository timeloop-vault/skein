//! The Tauri boundary for the design surface (#433): the preview base
//! URL, the list of previewable entries, and the reload watcher. Forwarders
//! to the daemon's dispatcher (#794); the folder always comes from the
//! database by room id, never from the frontend, and the logic is in
//! `skein-daemon`'s `dispatch/design.rs`.

use skein_daemon::dispatch::ClientStream;
use skein_proto::Request;
use skein_proto::request::DesignRequest;
use tauri::ipc::Channel;

use crate::commands::link::{Link, call_json, now_json};
use crate::tauri_stream_sink::TauriChannelSink;

fn design(request: DesignRequest) -> Request {
    Request::Design(request)
}

#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn design_preview_base(
    room_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    now_json(&link, design(DesignRequest::PreviewBase { room_id }), None)
}

#[tauri::command]
pub async fn design_list_entries(
    room_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, design(DesignRequest::ListEntries { room_id })).await
}

#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn design_watch_start(
    room_id: String,
    on_change: Channel<()>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let sink = ClientStream::Unit(Box::new(TauriChannelSink::new(on_change)));
    now_json(
        &link,
        design(DesignRequest::WatchStart { room_id }),
        Some(sink),
    )
}
