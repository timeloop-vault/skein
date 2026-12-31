//! The review-surface group (#794): the review pane's fifteen commands, each
//! on the blocking pool as before (#171/#172). The logic is in
//! `review_surface/` (`query`, `write`, `element`, `signoff`, `comments`);
//! this file decodes the arguments, looks up what the daemon pieces know (the
//! preview's served digests) and emits the one event.

use serde_json::Value;
use skein_proto::request::ReviewSurfaceRequest;
use skein_proto::{Reply, Response};

use super::{Dispatcher, arg, blocking, json};
use crate::db::Database;
use crate::design::entries::room_root;
use crate::event_sink;
use crate::review::{REVIEW_CHANGED_EVENT, ReviewChanged, now_ms};
use crate::review_surface::Scope;
use crate::review_surface::comments::{
    edit_comment_impl, mark_viewed_impl, reply_impl, resolve_thread_impl, set_base_impl,
};
use crate::review_surface::dto::NewThread;
use crate::review_surface::element::{SeenInput, element_threads_impl, seen_impl};
use crate::review_surface::image::image_bytes_impl;
use crate::review_surface::query::{file_impl, scope_impl};
use crate::review_surface::signoff::{self, SignoffStatus};
use crate::review_surface::write::add_thread_impl;
use crate::spawn_settings::{SpawnSettings, signoff_required};

/// An optional scope: absent or null is the branch scope.
fn opt_scope(command: &str, value: Option<Value>) -> Result<Scope, String> {
    match value {
        None | Some(Value::Null) => Ok(Scope::default()),
        Some(v) => arg(command, "scope", v),
    }
}

/// Resolve `required` from the stored room; an unknown room gets the default.
fn with_requirement(
    db: &Database,
    settings: &SpawnSettings,
    room_id: &str,
    mut status: SignoffStatus,
) -> Result<SignoffStatus, String> {
    status.required = db
        .room_by_id(room_id)?
        .map_or(settings.signoff_required, |room| {
            signoff_required(settings, &room)
        });
    Ok(status)
}

pub(super) async fn dispatch(d: &Dispatcher, request: ReviewSurfaceRequest) -> Response {
    let db = d.db.clone();
    match request {
        ReviewSurfaceRequest::Scope {
            room_id,
            cwd,
            scope,
            commit_sha,
        } => {
            let scope = opt_scope("review_scope", scope)?;
            json(
                &blocking(move || scope_impl(&db, &room_id, &cwd, scope, commit_sha.as_deref()))
                    .await?,
            )
        }
        ReviewSurfaceRequest::File {
            room_id,
            cwd,
            path,
            scope,
            commit_sha,
        } => {
            let scope = opt_scope("review_file", scope)?;
            json(
                &blocking(move || {
                    file_impl(&db, &room_id, &cwd, &path, scope, commit_sha.as_deref())
                })
                .await?,
            )
        }
        ReviewSurfaceRequest::ImageBytes {
            room_id,
            cwd,
            path,
            scope,
            commit_sha,
            side,
        } => {
            let scope: Scope = arg("review_image_bytes", "scope", scope)?;
            blocking(move || {
                image_bytes_impl(
                    &db,
                    &room_id,
                    &cwd,
                    &path,
                    scope,
                    commit_sha.as_deref(),
                    &side,
                    skein_review::MAX_IMAGE_BYTES,
                )
            })
            .await
            .map(Reply::Bytes)
        }
        ReviewSurfaceRequest::AddThread {
            room_id,
            cwd,
            thread,
        } => {
            let thread: NewThread = arg("review_add_thread", "thread", thread)?;
            let preview = d.preview.clone();
            json(
                &blocking(move || {
                    let served = preview.served_digests(&room_id);
                    add_thread_impl(&db, &room_id, &cwd, &thread, &served)
                })
                .await?,
            )
        }
        ReviewSurfaceRequest::ElementSeen {
            room_id,
            thread_id,
            seen,
        } => {
            let seen: SeenInput = arg("review_element_seen", "seen", seen)?;
            let preview = d.preview.clone();
            let emit_room = room_id.clone();
            let changed = blocking(move || {
                let root = room_root(&db, &room_id)?;
                let served = preview.served_digests(&room_id);
                seen_impl(&db, &room_id, &root, &thread_id, &seen, &served)
            })
            .await?;
            if changed
                && let Err(e) = event_sink::emit(
                    d.events.as_ref(),
                    REVIEW_CHANGED_EVENT,
                    &ReviewChanged {
                        room_id: emit_room.clone(),
                    },
                )
            {
                tracing::warn!(room_id = emit_room, error = %e, "review: element-seen emit failed");
            }
            json(&())
        }
        ReviewSurfaceRequest::ElementThreads { room_id, entry } => json(
            &blocking(move || {
                let root = room_root(&db, &room_id)?;
                element_threads_impl(&db, &room_id, &root, &entry)
            })
            .await?,
        ),
        ReviewSurfaceRequest::Reply {
            room_id,
            thread_id,
            body,
        } => json(&blocking(move || reply_impl(&db, room_id, thread_id, body, now_ms())).await?),
        ReviewSurfaceRequest::EditComment { comment_id, body } => {
            json(&blocking(move || edit_comment_impl(&db, &comment_id, &body, now_ms())).await?)
        }
        ReviewSurfaceRequest::DeleteComment { comment_id } => {
            json(&blocking(move || db.delete_review_comment(&comment_id)).await?)
        }
        ReviewSurfaceRequest::DeleteThread { thread_id } => {
            json(&blocking(move || db.delete_review_thread(&thread_id).map(|_| ())).await?)
        }
        ReviewSurfaceRequest::ResolveThread {
            thread_id,
            resolved,
        } => {
            json(&blocking(move || resolve_thread_impl(&db, &thread_id, resolved, now_ms())).await?)
        }
        ReviewSurfaceRequest::MarkViewed {
            room_id,
            path,
            content_hash,
            viewed,
        } => json(
            &blocking(move || {
                mark_viewed_impl(&db, &room_id, &path, &content_hash, viewed, now_ms())
            })
            .await?,
        ),
        ReviewSurfaceRequest::SetBase {
            room_id,
            cwd,
            base_ref,
        } => {
            json(&blocking(move || set_base_impl(&db, &room_id, &cwd, &base_ref, now_ms())).await?)
        }
        ReviewSurfaceRequest::SignoffStatus { room_id, cwd } => {
            let settings = d.spawn_env.snapshot();
            json(
                &blocking(move || {
                    let status = signoff::status_impl(&db, &room_id, &cwd)?;
                    with_requirement(&db, &settings, &room_id, status)
                })
                .await?,
            )
        }
        ReviewSurfaceRequest::SetSignoff {
            room_id,
            cwd,
            approved,
            note,
        } => {
            let settings = d.spawn_env.snapshot();
            json(
                &blocking(move || {
                    let status = signoff::set_impl(
                        &db,
                        &room_id,
                        &cwd,
                        approved,
                        note.as_deref(),
                        now_ms(),
                    )?;
                    with_requirement(&db, &settings, &room_id, status)
                })
                .await?,
            )
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &ReviewSurfaceRequest) -> bool {
    match request {
        ReviewSurfaceRequest::Scope { .. }
        | ReviewSurfaceRequest::File { .. }
        | ReviewSurfaceRequest::ImageBytes { .. }
        | ReviewSurfaceRequest::AddThread { .. }
        | ReviewSurfaceRequest::ElementSeen { .. }
        | ReviewSurfaceRequest::ElementThreads { .. }
        | ReviewSurfaceRequest::Reply { .. }
        | ReviewSurfaceRequest::EditComment { .. }
        | ReviewSurfaceRequest::DeleteComment { .. }
        | ReviewSurfaceRequest::DeleteThread { .. }
        | ReviewSurfaceRequest::ResolveThread { .. }
        | ReviewSurfaceRequest::MarkViewed { .. }
        | ReviewSurfaceRequest::SetBase { .. }
        | ReviewSurfaceRequest::SignoffStatus { .. }
        | ReviewSurfaceRequest::SetSignoff { .. } => true,
    }
}
