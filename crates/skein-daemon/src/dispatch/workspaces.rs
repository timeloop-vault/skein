//! The workspaces group (#981): the checkouts under the daemon's workspace
//! root and the folder browser. Directory reads, so on the blocking pool.

use skein_proto::Response;
use skein_proto::request::WorkspacesRequest;

use super::{Dispatcher, blocking, json};

pub(super) async fn dispatch(d: &Dispatcher, request: WorkspacesRequest) -> Response {
    let workspaces = d.workspaces.clone();
    match request {
        WorkspacesRequest::List => json(&blocking(move || Ok(workspaces.list())).await?),
        WorkspacesRequest::Browse { path } => {
            json(&blocking(move || workspaces.browse(&path)).await?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). Both do disk IO
/// on the blocking pool, like the fs group. No wildcard: a new command has to
/// decide.
pub(super) fn yields(request: &WorkspacesRequest) -> bool {
    match request {
        WorkspacesRequest::List | WorkspacesRequest::Browse { .. } => true,
    }
}
