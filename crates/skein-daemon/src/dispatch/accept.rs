//! The accept group (#1208): whether this daemon takes connections over the
//! network. Only the owner at the local socket may read or change it.

use skein_proto::Response;
use skein_proto::accept::AcceptLocalInfo;
use skein_proto::request::AcceptRequest;

use super::{ConnectionOrigin, Dispatcher, json};
use crate::accept::{AcceptChange, interfaces};

pub(super) async fn dispatch(
    d: &Dispatcher,
    origin: &ConnectionOrigin,
    request: AcceptRequest,
) -> Response {
    if *origin != ConnectionOrigin::Local {
        return Err("local_only".to_owned());
    }
    match request {
        AcceptRequest::Status => json(&d.accept.status()),
        AcceptRequest::Set {
            enabled,
            address,
            port,
            workspace_root,
        } => {
            let change = AcceptChange {
                enabled,
                address,
                port,
                workspace_root,
            };
            json(&d.accept.set(change).await?)
        }
        AcceptRequest::LocalInfo => {
            let info = tokio::task::spawn_blocking(|| AcceptLocalInfo {
                addresses: interfaces::local_addresses(),
                program: std::env::current_exe()
                    .ok()
                    .map(|p| p.to_string_lossy().into_owned()),
            })
            .await
            .map_err(|e| format!("accept.localInfo did not finish: {e}"))?;
            json(&info)
        }
    }
}

/// Whether `request` can await anything that yields (#920). Each command may
/// touch the settings file, the listener or the blocking pool. No wildcard: a
/// new command has to decide.
pub(super) fn yields(request: &AcceptRequest) -> bool {
    match request {
        AcceptRequest::Status | AcceptRequest::Set { .. } | AcceptRequest::LocalInfo => true,
    }
}
