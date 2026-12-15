//! The global manual todo list (#335), on the blocking pool.

use skein_proto::Response;
use skein_proto::request::TodosRequest;

use super::{Dispatcher, blocking, json};

pub(super) async fn dispatch(d: &Dispatcher, request: TodosRequest) -> Response {
    let db = d.db.clone();
    match request {
        TodosRequest::Load => json(&blocking(move || db.load_global_todos()).await?),
        TodosRequest::Save { todos } => {
            // The sequence is taken here, before the hop to the blocking
            // pool: it is what orders concurrent saves.
            let seq = db.next_save_seq();
            json(&blocking(move || db.save_global_todos_seq(&todos, seq)).await?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &TodosRequest) -> bool {
    match request {
        TodosRequest::Load | TodosRequest::Save { .. } => true,
    }
}
