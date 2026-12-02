//! The comment and view-state commands' logic (#794): what the Tauri
//! command bodies held before the dispatcher. Each runs on the blocking pool
//! in the dispatcher.

use super::Scope;
use super::dto::{CommentDto, ReviewScopeDto};
use super::query::scope_impl;
use crate::db::{Database, ReviewCommentRow};

/// Reply on an existing thread (D5: flat, with replies).
pub fn reply_impl(
    db: &Database,
    room_id: String,
    thread_id: String,
    body: String,
    now: i64,
) -> Result<CommentDto, String> {
    if body.trim().is_empty() {
        return Err("a comment needs a body".to_string());
    }
    if db.review_thread(&thread_id)?.is_none() {
        return Err("that thread no longer exists".to_string());
    }
    let row = ReviewCommentRow {
        id: uuid::Uuid::new_v4().to_string(),
        thread_id,
        room_id,
        author_kind: "user".to_string(),
        author_id: None,
        body,
        created_ms: now,
        updated_ms: now,
    };
    db.insert_review_comment(&row)?;
    Ok(CommentDto::from(row))
}

/// Edit a comment's text.
pub fn edit_comment_impl(
    db: &Database,
    comment_id: &str,
    body: &str,
    now: i64,
) -> Result<(), String> {
    if body.trim().is_empty() {
        return Err("a comment needs a body".to_string());
    }
    if db.update_review_comment(comment_id, body, now)? {
        Ok(())
    } else {
        Err("that comment no longer exists".to_string())
    }
}

/// Resolve or reopen a thread. Human-only: D8 keeps resolve out of the
/// agent's verbs, because an agent that can resolve its own comments removes
/// the gate the loop exists to provide.
pub fn resolve_thread_impl(
    db: &Database,
    thread_id: &str,
    resolved: bool,
    now: i64,
) -> Result<(), String> {
    let stamp = if resolved { Some(now) } else { None };
    if db.set_review_thread_resolved(thread_id, stamp, now)? {
        Ok(())
    } else {
        Err("that thread no longer exists".to_string())
    }
}

/// Mark a file as looked at, or un-mark it.
pub fn mark_viewed_impl(
    db: &Database,
    room_id: &str,
    path: &str,
    content_hash: &str,
    viewed: bool,
    now: i64,
) -> Result<(), String> {
    if viewed {
        db.set_review_viewed(room_id, path, content_hash, now)
    } else {
        db.clear_review_viewed(room_id, path)
    }
}

/// Point the room's review at a different base ref, then refetch the branch
/// scope.
pub fn set_base_impl(
    db: &Database,
    room_id: &str,
    cwd: &str,
    base_ref: &str,
    now: i64,
) -> Result<ReviewScopeDto, String> {
    db.set_review_base_ref(room_id, base_ref, now)?;
    scope_impl(db, room_id, cwd, Scope::Branch, None)
}
