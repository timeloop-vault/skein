//! The `harness_events` and `harness_actions` logs: the recent-rows
//! queries for each. The daemon writes `harness_events` itself.
//! Forwarders to the daemon's dispatcher (#794); the logic is in
//! `skein-daemon`'s `dispatch/harness_log.rs`.

use skein_proto::Request;
use skein_proto::request::HarnessLogRequest;

use super::link::{Link, call_json};

fn log(request: HarnessLogRequest) -> Request {
    Request::HarnessLog(request)
}

/// Read recent events for a single harness. Newest-first. Epic #50 L6.
#[tauri::command]
pub(crate) async fn db_recent_harness_events_by_harness(
    harness_id: String,
    since_ms: i64,
    limit: i64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessLogRequest::EventsByHarness {
        harness_id,
        since_ms,
        limit,
    };
    call_json(&link, log(request)).await
}

/// Read recent events across every harness in a room. Newest-first.
/// Epic #50 L6 — foundation for the L7 activity feed.
#[tauri::command]
pub(crate) async fn db_recent_harness_events_by_room(
    room_id: String,
    since_ms: i64,
    limit: i64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessLogRequest::EventsByRoom {
        room_id,
        since_ms,
        limit,
    };
    call_json(&link, log(request)).await
}

/// Read recent actions for a single harness. Newest-first.
#[tauri::command]
pub(crate) async fn db_recent_harness_actions_by_harness(
    harness_id: String,
    since_ms: i64,
    limit: i64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessLogRequest::ActionsByHarness {
        harness_id,
        since_ms,
        limit,
    };
    call_json(&link, log(request)).await
}

/// Read recent actions across every harness in a room. Newest-first.
/// Backs the Activity card.
#[tauri::command]
pub(crate) async fn db_recent_harness_actions_by_room(
    room_id: String,
    since_ms: i64,
    limit: i64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessLogRequest::ActionsByRoom {
        room_id,
        since_ms,
        limit,
    };
    call_json(&link, log(request)).await
}

/// Read recent actions of a single `kind` in a room. Backs the Plan
/// card (`kind = "plan_change"`) and other per-kind surfaces.
#[tauri::command]
pub(crate) async fn db_recent_harness_actions_by_room_and_kind(
    room_id: String,
    kind: String,
    since_ms: i64,
    limit: i64,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HarnessLogRequest::ActionsByRoomAndKind {
        room_id,
        kind,
        since_ms,
        limit,
    };
    call_json(&link, log(request)).await
}

/// Current context size per harness, from each one's newest `turn_cost`
/// row. Harnesses with no row, or none we can read, are omitted (#368).
#[tauri::command]
pub(crate) async fn db_harness_context_sizes(
    harness_ids: Vec<String>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, log(HarnessLogRequest::ContextSizes { harness_ids })).await
}
