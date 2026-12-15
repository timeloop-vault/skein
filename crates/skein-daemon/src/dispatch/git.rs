//! The git group (#794): what the `git_*` Tauri commands did. Disk-walking
//! commands run on the blocking pool (#171). The pure and watch commands are
//! plain functions in the app, so their arms never await anything that can
//! yield and they complete under `DaemonLink::request_now`.

use skein_proto::request::GitRequest;
use skein_proto::{RequestName, Response};

use super::{ClientStream, Dispatcher, blocking, json, missing_stream, reject_stream};
use crate::git::{
    git_add_worktree_impl, git_diff_impl, git_head_branch_impl, git_head_watch_start_impl,
    git_inspect_folder_impl, git_is_repo_impl, git_propose_worktree_path_impl,
    git_restore_worktree_impl, git_status_impl, git_watch_start_impl, repo_identity_impl,
};
use crate::stream_sink::StreamSink;

/// A unit sink for a watch request, or the error for no/other stream.
fn unit_sink(
    name: RequestName,
    stream: Option<ClientStream>,
) -> Result<Box<dyn StreamSink<()>>, String> {
    match stream {
        Some(ClientStream::Unit(sink)) => Ok(sink),
        Some(_) => Err(format!("{name} needs a unit stream")),
        None => Err(missing_stream(name)),
    }
}

pub(super) async fn dispatch(
    d: &Dispatcher,
    name: RequestName,
    request: GitRequest,
    stream: Option<ClientStream>,
) -> Response {
    match request {
        GitRequest::WatchStart { path, skip_ignored } => {
            let sink = unit_sink(name, stream)?;
            return json(&git_watch_start_impl(
                &d.watcher,
                &path,
                sink,
                skip_ignored,
            )?);
        }
        GitRequest::HeadWatchStart { path } => {
            let sink = unit_sink(name, stream)?;
            return json(&git_head_watch_start_impl(&d.watcher, &path, sink)?);
        }
        _ => reject_stream(name, stream.as_ref())?,
    }
    match request {
        GitRequest::ProposeWorktreePath {
            repo_path,
            task_slug,
        } => json(&git_propose_worktree_path_impl(&repo_path, &task_slug)),
        GitRequest::WatchStop { id } => {
            d.watcher.stop(&id);
            json(&())
        }
        GitRequest::IsRepo { path } => json(&blocking(move || Ok(git_is_repo_impl(&path))).await?),
        GitRequest::InspectFolder { path } => {
            json(&blocking(move || git_inspect_folder_impl(&path)).await?)
        }
        GitRequest::RepoIdentity { path } => {
            json(&blocking(move || repo_identity_impl(&path)).await?)
        }
        GitRequest::HeadBranch { path } => {
            json(&blocking(move || Ok(git_head_branch_impl(&path))).await?)
        }
        GitRequest::AddWorktree {
            repo_path,
            branch,
            base_branch,
            worktree_path,
        } => json(
            &blocking(move || {
                git_add_worktree_impl(&repo_path, &branch, &base_branch, &worktree_path)
            })
            .await?,
        ),
        GitRequest::RestoreWorktree {
            repo_path,
            branch,
            worktree_path,
        } => json(
            &blocking(move || git_restore_worktree_impl(&repo_path, &branch, &worktree_path))
                .await?,
        ),
        GitRequest::Status { path } => json(&blocking(move || git_status_impl(&path)).await?),
        GitRequest::Diff { path } => json(&blocking(move || git_diff_impl(&path)).await?),
        GitRequest::WatchStart { .. } | GitRequest::HeadWatchStart { .. } => {
            unreachable!("handled above")
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &GitRequest) -> bool {
    match request {
        GitRequest::IsRepo { .. }
        | GitRequest::InspectFolder { .. }
        | GitRequest::RepoIdentity { .. }
        | GitRequest::HeadBranch { .. }
        | GitRequest::AddWorktree { .. }
        | GitRequest::RestoreWorktree { .. }
        | GitRequest::Status { .. }
        | GitRequest::Diff { .. } => true,
        GitRequest::ProposeWorktreePath { .. }
        | GitRequest::WatchStart { .. }
        | GitRequest::HeadWatchStart { .. }
        | GitRequest::WatchStop { .. } => false,
    }
}
