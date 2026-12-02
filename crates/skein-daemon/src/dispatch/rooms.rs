//! The rooms group (#794): what `db_load_rooms`, `rooms_apply`,
//! `rooms_execute` and `rooms_flush` did in the Tauri shell. The store writes
//! sqlite, so the work runs on the blocking pool, off the runtime's core
//! threads (#171). Blocking-pool tasks can overtake each other; the client
//! sends serially (it awaits each call before the next), which is the
//! ordering guarantee.

use skein_proto::request::RoomsRequest;
use skein_proto::{Reply, Response};

use super::Dispatcher;

fn json<T: serde::Serialize>(v: &T) -> Response {
    serde_json::to_value(v)
        .map(Reply::Json)
        .map_err(|e| e.to_string())
}

pub(super) async fn dispatch(d: &Dispatcher, request: RoomsRequest) -> Response {
    match request {
        // #731/#753: the first load that returns rooms also runs the boot
        // preparation; see `BootResume`.
        RoomsRequest::Load => {
            let (db, store, boot) = (d.db.clone(), d.rooms.clone(), d.boot_resume.clone());
            json(&blocking(move || boot.load_rooms(&db, &store)).await?)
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
        RoomsRequest::Flush => {
            let store = d.rooms.clone();
            json(&blocking(move || store.flush()).await?)
        }
    }
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}
