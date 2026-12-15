//! Room persistence: the boot-time load (`db_load_rooms`), the mutation
//! path (`rooms_apply`), the intent path (`rooms_execute`) and the shutdown
//! flush (`rooms_flush`). Forwarders to the daemon's dispatcher (#794); the
//! logic, docs on ordering and the blocking pool are in `skein-daemon`'s
//! `dispatch/rooms.rs`.

use skein_proto::Request;
use skein_proto::request::RoomsRequest;
use skein_proto::room_commands::RoomCommand;
use skein_proto::room_mutations::RoomMutation;

use super::link::{Link, call_json};

/// Every room in the DB plus any quarantined rows (#167); the frontend calls
/// it once at boot. Returns the daemon's `LoadOutcome`.
#[tauri::command]
pub(crate) async fn db_load_rooms(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Rooms(RoomsRequest::Load)).await
}

/// Applies a batch of room mutations through the daemon's `RoomStore` (#729).
#[tauri::command]
pub(crate) async fn rooms_apply(
    client_id: String,
    mutations: Vec<RoomMutation>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = RoomsRequest::Apply {
        client_id,
        mutations,
    };
    call_json(&link, Request::Rooms(request)).await
}

/// Carries out intent commands through the daemon's `RoomStore` (#756).
#[tauri::command]
pub(crate) async fn rooms_execute(
    client_id: String,
    commands: Vec<RoomCommand>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = RoomsRequest::Execute {
        client_id,
        commands,
    };
    call_json(&link, Request::Rooms(request)).await
}

/// Every stored room (archived and retired included), a JSON array of rooms,
/// from the daemon's read-only `rooms list` (#758). The webview reads a room's
/// authoritative `revision` from it.
#[tauri::command]
pub(crate) async fn rooms_list(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Rooms(RoomsRequest::List)).await
}

/// Writes out any coalesced room changes the store still holds (window close,
/// update install, page hide).
#[tauri::command]
pub(crate) async fn rooms_flush(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Rooms(RoomsRequest::Flush)).await
}
