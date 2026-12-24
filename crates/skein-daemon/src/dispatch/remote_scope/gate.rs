//! The gate a `Remote` request passes before its group handler runs (#982).
//! `dispatch_with` calls it for `ConnectionOrigin::Remote` only; a `Local`
//! request never reaches this module.

use std::path::{Path, PathBuf};

use skein_proto::{Request, RequestName};

use super::RemoteScope;
use super::claims::{Claim, check_id, claims};
use crate::db::Database;
use crate::dispatch::{Dispatcher, blocking};
use crate::harness_runner::structured_cwd;
use crate::room_store::RoomStore;
use crate::structured::trust::trust_roots;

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
    let store = std::sync::Arc::clone(&d.rooms);
    let root = d.workspaces.root().map(std::path::Path::to_path_buf);
    if Dispatcher::yields(request) {
        blocking(move || check_paths(&db, &store, root.as_deref(), &paths)).await
    } else {
        check_paths(&db, &store, root.as_deref(), &paths)
    }
}

/// The folder a structured session of `harness_id` would start in, read from
/// the store the runner reads.
fn harness_folder(store: &RoomStore, harness_id: &str) -> Option<String> {
    let (room_id, harness) = store.find_harness(harness_id)?;
    let rooms = store.rooms();
    let room = rooms.iter().find(|r| r.id == room_id)?;
    structured_cwd(room, &harness)
}

fn check_paths(
    db: &Database,
    store: &RoomStore,
    root: Option<&Path>,
    paths: &[Claim],
) -> Result<(), String> {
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
            Claim::HarnessFolder(harness_id) => {
                // Unknown harness or no folder: the handler's own error.
                match harness_folder(store, harness_id) {
                    Some(cwd) => scope
                        .check_scoped(&cwd)
                        .and_then(|_| check_trust_target(&scope, &cwd)),
                    None => continue,
                }
            }
            Claim::Id(_) => continue,
        }?;
    }
    Ok(())
}

const TRUST_OUT_OF_SCOPE: &str = "trust_out_of_scope: trusting this folder would cover a \
     repository folder outside this host's workspace scope; answer it on the host itself";

/// A trust "yes" is recorded for [`trust_roots`]' target, not for `cwd`, so
/// that folder must be in the scope as well. The refusal names no path.
fn check_trust_target(scope: &RemoteScope, cwd: &str) -> Result<PathBuf, String> {
    trust_roots(Path::new(cwd))
        .target()
        .to_str()
        .and_then(|target| scope.check_scoped(target).ok())
        .ok_or_else(|| TRUST_OUT_OF_SCOPE.to_owned())
}
