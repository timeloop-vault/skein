//! The Tauri boundary.
//!
//! Fifteen commands, all forwarders to the daemon's dispatcher (#794). The
//! logic, the blocking-pool use (#171/#172) and the one event are in
//! `skein-daemon`'s `dispatch/review_surface.rs` and `review_surface/`.

use skein_proto::Request;
use skein_proto::request::ReviewSurfaceRequest as R;

use crate::commands::link::{Link, call_bytes, call_json};

type Json = Result<serde_json::Value, String>;

async fn call(link: &Link, r: R) -> Json {
    call_json(link, Request::ReviewSurface(r)).await
}

/// The review header, commit list and file list for one scope.
#[tauri::command]
pub async fn review_scope(
    room_id: String,
    cwd: String,
    scope: Option<serde_json::Value>,
    commit_sha: Option<String>,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::Scope {
        room_id,
        cwd,
        scope,
        commit_sha,
    };
    call(&link, r).await
}

/// One file's diff, plus every thread on it re-anchored to right now.
#[tauri::command]
pub async fn review_file(
    room_id: String,
    cwd: String,
    path: String,
    scope: Option<serde_json::Value>,
    commit_sha: Option<String>,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::File {
        room_id,
        cwd,
        path,
        scope,
        commit_sha,
    };
    call(&link, r).await
}

/// One side of one image file's raw bytes, for the review pane's
/// before/after preview (#409). Returns the same `ArrayBuffer` shape
/// `fs::read_image_bytes` does — an `ipc::Response`, not JSON, since
/// base64 doesn't scale to a multi-megabyte screenshot.
#[tauri::command]
pub async fn review_image_bytes(
    room_id: String,
    cwd: String,
    path: String,
    scope: serde_json::Value,
    commit_sha: Option<String>,
    side: String,
    link: tauri::State<'_, Link>,
) -> Result<tauri::ipc::Response, String> {
    let r = R::ImageBytes {
        room_id,
        cwd,
        path,
        scope,
        commit_sha,
        side,
    };
    call_bytes(&link, Request::ReviewSurface(r)).await
}

/// Open a thread with its first comment.
#[tauri::command]
pub async fn review_add_thread(
    room_id: String,
    cwd: String,
    thread: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::AddThread {
        room_id,
        cwd,
        thread,
    };
    call(&link, r).await
}

/// Record where the design pane found an element thread's element
/// (#434). The daemon emits `skein://review-changed` when the placement
/// materially changed.
#[tauri::command]
pub async fn review_element_seen(
    room_id: String,
    thread_id: String,
    seen: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::ElementSeen {
        room_id,
        thread_id,
        seen,
    };
    call(&link, r).await
}

/// Every element thread on one entry HTML, resolved included — the
/// design pane's fetch. Needs no git, so it works in a non-git room.
#[tauri::command]
pub async fn review_element_threads(
    room_id: String,
    entry: String,
    link: tauri::State<'_, Link>,
) -> Json {
    call(&link, R::ElementThreads { room_id, entry }).await
}

/// Reply on an existing thread (D5: flat, with replies).
#[tauri::command]
pub async fn review_reply(
    room_id: String,
    thread_id: String,
    body: String,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::Reply {
        room_id,
        thread_id,
        body,
    };
    call(&link, r).await
}

/// Edit a comment's text.
#[tauri::command]
pub async fn review_edit_comment(
    comment_id: String,
    body: String,
    link: tauri::State<'_, Link>,
) -> Json {
    call(&link, R::EditComment { comment_id, body }).await
}

/// Delete a comment. Returns the thread id when that emptied the whole
/// thread, so the caller can drop it from the gutter.
#[tauri::command]
pub async fn review_delete_comment(comment_id: String, link: tauri::State<'_, Link>) -> Json {
    call(&link, R::DeleteComment { comment_id }).await
}

/// Delete a whole thread and every comment on it.
#[tauri::command]
pub async fn review_delete_thread(thread_id: String, link: tauri::State<'_, Link>) -> Json {
    call(&link, R::DeleteThread { thread_id }).await
}

/// Resolve or reopen a thread. Human-only (D8).
#[tauri::command]
pub async fn review_resolve_thread(
    thread_id: String,
    resolved: bool,
    link: tauri::State<'_, Link>,
) -> Json {
    call(
        &link,
        R::ResolveThread {
            thread_id,
            resolved,
        },
    )
    .await
}

/// Mark a file as looked at, or un-mark it.
#[tauri::command]
pub async fn review_mark_viewed(
    room_id: String,
    path: String,
    content_hash: String,
    viewed: bool,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::MarkViewed {
        room_id,
        path,
        content_hash,
        viewed,
    };
    call(&link, r).await
}

/// Point the room's review at a different base ref.
#[tauri::command]
pub async fn review_set_base(
    room_id: String,
    cwd: String,
    base_ref: String,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::SetBase {
        room_id,
        cwd,
        base_ref,
    };
    call(&link, r).await
}

// ── the reviewer's sign-off (#214) ────────────────────────────────

/// Where the room's review stands: approved, stale, or neither.
#[tauri::command]
pub async fn review_signoff_status(
    room_id: String,
    cwd: String,
    link: tauri::State<'_, Link>,
) -> Json {
    call(&link, R::SignoffStatus { room_id, cwd }).await
}

/// Approve the room's work, or withdraw an approval. The approved sha is
/// read in the daemon, not taken from the caller.
#[tauri::command]
pub async fn review_set_signoff(
    room_id: String,
    cwd: String,
    approved: bool,
    note: Option<String>,
    link: tauri::State<'_, Link>,
) -> Json {
    let r = R::SetSignoff {
        room_id,
        cwd,
        approved,
        note,
    };
    call(&link, r).await
}
