//! The design surface's commands (#433). The preview-base and watch arms are
//! plain functions in effect (the watch is started synchronously), so they
//! never yield and complete under `DaemonLink::request_now`; the entry walk
//! runs on the blocking pool.

use skein_proto::request::DesignRequest;
use skein_proto::{RequestName, Response};

use super::{ClientStream, Dispatcher, blocking, json, missing_stream, reject_stream};
use crate::design::entries::{list_entries_for_room, room_root, start_design_watch};

pub(super) async fn dispatch(
    d: &Dispatcher,
    name: RequestName,
    request: DesignRequest,
    stream: Option<ClientStream>,
) -> Response {
    if let DesignRequest::WatchStart { room_id } = request {
        let sink = match stream {
            Some(ClientStream::Unit(sink)) => sink,
            Some(_) => return Err(format!("{name} needs a unit stream")),
            None => return Err(missing_stream(name)),
        };
        return json(&watch_start(d, &room_id, sink)?);
    }
    reject_stream(name, stream.as_ref())?;
    match request {
        DesignRequest::PreviewBase { room_id } => json(&preview_base(d, &room_id)?),
        DesignRequest::ListEntries { room_id } => {
            let db = d.db.clone();
            json(&blocking(move || list_entries_for_room(&db, &room_id)).await?)
        }
        DesignRequest::Fetch {
            room_id,
            path,
            query,
            offset,
        } => super::design_fetch::fetch(d, &room_id, &path, query.as_deref(), offset).await,
        DesignRequest::WatchStart { .. } => unreachable!("handled above"),
    }
}

fn preview_base(d: &Dispatcher, room_id: &str) -> Result<String, String> {
    let port = d.preview_endpoint.port()?;
    room_root(&d.db, room_id)?;
    let token = d.preview.mint(room_id);
    Ok(format!("http://127.0.0.1:{port}/preview/{token}/"))
}

fn watch_start(
    d: &Dispatcher,
    room_id: &str,
    sink: Box<dyn crate::stream_sink::StreamSink<()>>,
) -> Result<String, String> {
    let root = room_root(&d.db, room_id)?;
    let canonical = dunce::canonicalize(&root).map_err(|e| e.to_string())?;
    let id = uuid::Uuid::new_v4().to_string();
    tracing::info!(room_id = %room_id, root = %canonical.display(), "design watch start");
    start_design_watch(&d.watcher, id.clone(), &canonical, move || {
        // Fails only if the frontend dropped its half.
        let _ = sink.send(());
    })
    .map_err(|e| e.to_string())?;
    Ok(id)
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &DesignRequest) -> bool {
    match request {
        // Reads the file.
        DesignRequest::ListEntries { .. } | DesignRequest::Fetch { .. } => true,
        DesignRequest::PreviewBase { .. } | DesignRequest::WatchStart { .. } => false,
    }
}
