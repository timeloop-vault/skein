//! The review-baseline group (#794): pending, accept, reject and discovery
//! start. The first three run on the blocking pool as before (#171/#172).
//! `DiscoveryStart` was a plain function in the app: its arm awaits nothing,
//! so it completes under `DaemonLink::request_now`; the catch-up sweep it
//! kicks off runs on its own thread, as it ran off the async runtime before.

use skein_proto::Response;
use skein_proto::request::ReviewRequest;
use skein_review::Hunk;

use super::arg;
use super::{Dispatcher, blocking, json};
use crate::review::{accept_impl, catch_up_and_emit, pending_impl, reject_impl, start_discovery};

pub(super) async fn dispatch(d: &Dispatcher, request: ReviewRequest) -> Response {
    let db = d.db.clone();
    match request {
        ReviewRequest::Pending { room_id, cwd } => {
            json(&blocking(move || pending_impl(&db, &room_id, &cwd)).await?)
        }
        ReviewRequest::Accept {
            room_id,
            cwd,
            path,
            hunks,
            content_hash,
        } => {
            let hunks: Vec<Hunk> = arg("review_accept", "hunks", hunks)?;
            json(
                &blocking(move || {
                    accept_impl(
                        &db,
                        &room_id,
                        &cwd,
                        path.as_deref(),
                        &hunks,
                        content_hash.as_deref(),
                    )
                })
                .await?,
            )
        }
        ReviewRequest::Reject {
            room_id,
            cwd,
            path,
            hunks,
            content_hash,
        } => {
            let hunks: Vec<Hunk> = arg("review_reject", "hunks", hunks)?;
            json(
                &blocking(move || {
                    reject_impl(&db, &room_id, &cwd, &path, &hunks, content_hash.as_deref())
                })
                .await?,
            )
        }
        ReviewRequest::DiscoveryStart { room_id, cwd } => {
            let id = start_discovery(&room_id, &cwd, &d.events, &d.db, &d.watcher)?;
            let events = d.events.clone();
            let spawned = std::thread::Builder::new()
                .name("skein-review-catchup".to_owned())
                .spawn(move || catch_up_and_emit(&events, &db, &room_id, &cwd));
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "review: could not start the discovery catch-up");
            }
            json(&id)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &ReviewRequest) -> bool {
    match request {
        ReviewRequest::Pending { .. }
        | ReviewRequest::Accept { .. }
        | ReviewRequest::Reject { .. } => true,
        ReviewRequest::DiscoveryStart { .. } => false,
    }
}
