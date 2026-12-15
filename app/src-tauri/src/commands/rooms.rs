//! Room persistence: the boot-time load (`db_load_rooms`), the mutation
//! intent path (`rooms_execute`), the read-only `rooms_list` and the shutdown
//! flush (`rooms_flush`). Forwarders to the daemon's dispatcher (#794); the
//! logic, docs on ordering and the blocking pool are in `skein-daemon`'s
//! `dispatch/rooms.rs`.

use skein_proto::Request;
use skein_proto::request::RoomsRequest;
use skein_proto::room_commands::RoomCommand;

use super::link::{Link, call_json};

/// Every room in the DB plus any quarantined rows (#167); the frontend calls
/// it once at boot. Returns the daemon's `LoadOutcome`.
#[tauri::command]
pub(crate) async fn db_load_rooms(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Rooms(RoomsRequest::Load)).await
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

/// Looks at the room's folder again and stores the daemon's verdict (#842).
/// Returns the room's resulting gate (`null` = not gated).
#[tauri::command]
pub(crate) async fn rooms_recheck_gate(
    room_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Rooms(RoomsRequest::RecheckGate { room_id })).await
}

/// The reviewer's "it's the same repo" (#842). Refused `unknown_room`,
/// `folder_missing` or `not_storable`; otherwise returns the resulting gate.
#[tauri::command]
pub(crate) async fn rooms_confirm_same_repo(
    room_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(
        &link,
        Request::Rooms(RoomsRequest::ConfirmSameRepo { room_id }),
    )
    .await
}

/// Writes out any coalesced room changes the store still holds (window close,
/// update install, page hide).
#[tauri::command]
pub(crate) async fn rooms_flush(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Rooms(RoomsRequest::Flush)).await
}
