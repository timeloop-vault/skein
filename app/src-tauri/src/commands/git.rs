//! The git commands (Phases 5a/5b, #164, #171, #226, #418, #563, #637).
//! Forwarders to the daemon's dispatcher (#794); the logic and DTOs live in
//! `skein-daemon`'s `git.rs` and `dispatch/git.rs`. This file only turns the
//! frontend's channel into a sink for the two watch commands.

use skein_daemon::dispatch::ClientStream;
use skein_proto::Request;
use skein_proto::request::GitRequest;
use tauri::ipc::Channel;

use super::link::{Link, call_json, now_json};
use crate::tauri_stream_sink::TauriChannelSink;

fn git(request: GitRequest) -> Request {
    Request::Git(request)
}

/// Returns true iff `path` is a git repository (per libgit2).
#[tauri::command]
pub async fn git_is_repo(
    path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, git(GitRequest::IsRepo { path })).await
}

/// Inspect a folder for the New Room dialog: existence, repo-ness,
/// worktree resolution and the branch list, in a single call.
#[tauri::command]
pub async fn git_inspect_folder(
    path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, git(GitRequest::InspectFolder { path })).await
}

/// The repository identity of `path` (root commit ids + origin URL);
/// `null` when the path is missing or not a repo.
#[tauri::command]
pub async fn git_repo_identity(
    path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, git(GitRequest::RepoIdentity { path })).await
}

/// Current HEAD branch name, or `null` for detached HEAD / unborn branch /
/// non-repo path. `room.branch` is captured at room creation and doesn't
/// follow `git checkout`, so the status bar asks on every watcher tick.
#[tauri::command]
pub async fn git_head_branch(
    path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, git(GitRequest::HeadBranch { path })).await
}

/// Default path proposal for a worktree under `repo_path` named after
/// `task_slug`. Pure function; no filesystem access, so it stays a plain
/// `fn` and does not yield.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn git_propose_worktree_path(
    repo_path: String,
    task_slug: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = GitRequest::ProposeWorktreePath {
        repo_path,
        task_slug,
    };
    now_json(&link, git(request), None)
}

/// Create a new worktree on a fresh branch. Returns the worktree path
/// (which the frontend uses as the new room's `cwd`). `ADD_WORKTREE_LOCK`
/// serializes it in the daemon.
#[tauri::command]
pub async fn git_add_worktree(
    repo_path: String,
    branch: String,
    base_branch: String,
    worktree_path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = GitRequest::AddWorktree {
        repo_path,
        branch,
        base_branch,
        worktree_path,
    };
    call_json(&link, git(request)).await
}

/// Re-attach an existing branch as a worktree at `worktree_path` (#164):
/// the room's worktree directory was deleted but its branch survives.
/// Never creates or moves a branch.
#[tauri::command]
pub async fn git_restore_worktree(
    repo_path: String,
    branch: String,
    worktree_path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = GitRequest::RestoreWorktree {
        repo_path,
        branch,
        worktree_path,
    };
    call_json(&link, git(request)).await
}

/// Snapshot of the worktree's status — every changed file relative to
/// HEAD, sorted by path.
#[tauri::command]
pub async fn git_status(
    path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, git(GitRequest::Status { path })).await
}

/// Start a recursive filesystem watcher rooted at `path`. `on_change`
/// is fired (with no payload) every time a debounced quiet-window
/// passes after a real change — the frontend re-runs `git_status` in
/// response. Returns an opaque id; pass it to `git_watch_stop` to end
/// the watch. What is watched, and `skip_ignored` (#637), are documented
/// on `git_watch_start_impl` in the daemon.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn git_watch_start(
    path: String,
    on_change: Channel<()>,
    skip_ignored: Option<bool>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let sink = ClientStream::Unit(Box::new(TauriChannelSink::new(on_change)));
    let request = GitRequest::WatchStart { path, skip_ignored };
    now_json(&link, git(request), Some(sink))
}

/// Watch only the git dir that holds `path`'s `HEAD` (non-recursive) and
/// fire `on_change` when `HEAD` itself is touched. `null` when `path` is
/// not a repo (nothing watched). Stop it with `git_watch_stop`.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn git_head_watch_start(
    path: String,
    on_change: Channel<()>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let sink = ClientStream::Unit(Box::new(TauriChannelSink::new(on_change)));
    now_json(&link, git(GitRequest::HeadWatchStart { path }), Some(sink))
}

#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub fn git_watch_stop(
    id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    now_json(&link, git(GitRequest::WatchStop { id }), None)
}

/// Structured diff of every changed file in the worktree against HEAD.
/// One entry per file; binary files have `binary: true` and empty hunks.
#[tauri::command]
pub async fn git_diff(
    path: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, git(GitRequest::Diff { path })).await
}
