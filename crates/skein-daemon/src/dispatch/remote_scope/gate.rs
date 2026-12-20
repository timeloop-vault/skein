//! The gate a `Remote` request passes before its group handler runs (#982).
//! `dispatch_with` calls it for `ConnectionOrigin::Remote` only; a `Local`
//! request never reaches this module.

use std::path::Path;

use skein_proto::{Request, RequestName};

use super::RemoteScope;
use super::claims::{Claim, check_id, claims};
use crate::db::Database;
use crate::dispatch::{Dispatcher, blocking};

/// Refuses, with a bare code, a request that carries a path or an id out of
/// the remote scope, or that a remote origin may not make at all.
///
/// The claims are read from the request without touching the disk, and the
/// ids are checked on the spot. A request with no path claim (most of them)
/// costs nothing more. One with path claims resolves them against the disk
/// and the room list (sqlite). A request that can yield
/// (`Dispatcher::yields`) does that on the blocking pool, like the
/// workspaces group. One that cannot yield may arrive as a `RequestNow`
/// frame: the network transport routes it to `request_now_with` with the
/// `Remote` context, and `InProcessLink` polls it once. There the check runs
/// inline, with no await, as those handlers already do their own disk work
/// inline; `blocking` would refuse it in the poll.
///
/// # Errors
/// The refusal code; one `info` line says which request and device.
pub(in crate::dispatch) async fn gate(
    d: &Dispatcher,
    device_id: &str,
    name: RequestName,
    request: &Request,
) -> Result<(), String> {
    let result = check(d, request).await;
    if let Err(code) = &result {
        tracing::info!(device = %device_id, request = %name, code = %code, "remote request refused");
    }
    result
}

async fn check(d: &Dispatcher, request: &Request) -> Result<(), String> {
    let claims = claims(request).map_err(str::to_owned)?;
    for claim in &claims {
        if let Claim::Id(id) = claim {
            check_id(id).map_err(str::to_owned)?;
        }
    }
    let paths: Vec<Claim> = claims
        .into_iter()
        .filter(|c| !matches!(c, Claim::Id(_)))
        .collect();
    if paths.is_empty() {
        return Ok(());
    }
    let db = std::sync::Arc::clone(&d.db);
    let root = d.workspaces.root().map(std::path::Path::to_path_buf);
    if Dispatcher::yields(request) {
        blocking(move || check_paths(&db, root.as_deref(), &paths)).await
    } else {
        check_paths(&db, root.as_deref(), &paths)
    }
}

fn check_paths(db: &Database, root: Option<&Path>, paths: &[Claim]) -> Result<(), String> {
    // Fail closed: no room list, no scope.
    let cwds = db.room_cwds()?;
    let scope = RemoteScope::new(root, &cwds);
    for claim in paths {
        match claim {
            Claim::Scoped(p) => scope.check_scoped(p),
            Claim::Review { cwd, path, exact } => scope.check_review(cwd, path, *exact),
            Claim::Root(p) => scope.check_root(p),
            Claim::RoomFolder(room_id) => {
                // Unknown room or no folder: the handler's own error.
                match db.room_by_id(room_id)?.and_then(|r| r.cwd) {
                    Some(cwd) if !cwd.is_empty() => scope.check_scoped(&cwd),
                    _ => continue,
                }
            }
            Claim::Id(_) => continue,
        }?;
    }
    Ok(())
}
