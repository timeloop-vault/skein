//! The rooms group (#794): what `db_load_rooms`, `rooms_apply`,
//! `rooms_execute` and `rooms_flush` did in the Tauri shell. The store writes
//! sqlite, so the work runs on the blocking pool, off the runtime's core
//! threads (#171). Blocking-pool tasks can overtake each other; the client
//! sends serially (it awaits each call before the next), which is the
//! ordering guarantee.

use skein_proto::Response;
use skein_proto::request::RoomsRequest;

use super::{Dispatcher, blocking, json};
use crate::room_gate;

pub(super) async fn dispatch(d: &Dispatcher, request: RoomsRequest) -> Response {
    match request {
        // #731/#785: the process's first load also normalises the stored
        // rooms (`RoomStore::load_with`); see `RoomsLoader`.
        RoomsRequest::Load => {
            let (db, store, loader) = (d.db.clone(), d.rooms.clone(), d.rooms_loader.clone());
            json(&blocking(move || loader.load_rooms(&db, &store)).await?)
        }
        RoomsRequest::Apply {
            client_id,
            mutations,
        } => {
            let store = d.rooms.clone();
            json(&blocking(move || store.apply(&client_id, mutations)).await?)
        }
        RoomsRequest::Execute {
            client_id,
            commands,
        } => {
            let store = d.rooms.clone();
            json(&blocking(move || store.execute(&client_id, commands)).await?)
        }
        // #800: read-only. The authoritative in-memory copy once loaded
        // (the daemon loads at start); the stored rows before that.
        RoomsRequest::List => {
            if let Some(rooms) = d.rooms.rooms_if_loaded() {
                return json(&rooms);
            }
            let db = d.db.clone();
            json(&blocking(move || db.all_rooms()).await?)
        }
        RoomsRequest::Flush => {
            let store = d.rooms.clone();
            json(&blocking(move || store.flush()).await?)
        }
        // #842: disk and git work, so on the blocking pool, outside the
        // store lock.
        RoomsRequest::RecheckGate { room_id } => {
            let store = d.rooms.clone();
            json(&blocking(move || room_gate::recheck_gate(&store, &room_id)).await?)
        }
        RoomsRequest::ConfirmSameRepo { room_id } => {
            let store = d.rooms.clone();
            json(&blocking(move || room_gate::confirm_same_repo(&store, &room_id)).await?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &RoomsRequest) -> bool {
    match request {
        RoomsRequest::Load
        | RoomsRequest::Apply { .. }
        | RoomsRequest::Execute { .. }
        | RoomsRequest::List
        | RoomsRequest::Flush
        | RoomsRequest::RecheckGate { .. }
        | RoomsRequest::ConfirmSameRepo { .. } => true,
    }
}
