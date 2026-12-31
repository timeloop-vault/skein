//! What a request asks of the disk: the paths a remote origin's request
//! carries, and which rule each falls under (#982). Pure: no disk, no state.
//!
//! Exhaustive on purpose. Every request group is one arm of [`claims`], and
//! every group that carries a path matches each of its variants by name, with
//! no wildcard: a new request or command does not compile until someone has
//! decided what it claims.

use serde_json::Value;
use skein_proto::Request;
use skein_proto::request::{
    DesignRequest, FsRequest, GitRequest, HarnessEventsRequest, HermesActionsRequest,
    HermesProfileRequest, ResumeRequest, ReviewRequest, ReviewSurfaceRequest, RoomsRequest,
    RunnerRequest, SpawnEnvRequest, StructuredRequest, WorkspacesRequest,
};
use skein_proto::room_commands::RoomCommand;
use skein_proto::rooms::Harness;

/// One path a request carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Claim {
    /// Rule 1: under a room folder or the workspace root.
    Scoped(String),
    /// Rule 1 for a review file of the room folder `cwd`, named the way the
    /// review handlers name it: `relative_key(cwd, path)`, then
    /// `abs_path(cwd, key)`. With `exact`, the handler passes `path` itself to
    /// `abs_path` (accept, reject), so the key must equal it.
    Review {
        cwd: String,
        path: String,
        exact: bool,
    },
    /// Rule 2: under the workspace root, rooms do not count.
    Root(String),
    /// An id that a handler or a later spawn turns into a file name: checked
    /// without the disk by [`check_id`].
    Id(String),
    /// Rule 1 for the stored folder of this room id: the gate looks the
    /// folder up and applies [`RemoteScope::check_scoped`] to it. An unknown
    /// room or one with no folder passes, for the handler to refuse.
    RoomFolder(String),
    /// Rule 1 for the folder a structured session of this harness id starts
    /// in (its own `cwd`, else its room's), looked up by the gate. An unknown
    /// harness or one with no folder passes, for the handler to refuse. The
    /// folder a trust "yes" would cover, which can lie above it (the
    /// repository root, or a linked worktree's main checkout), must pass too.
    HarnessFolder(String),
}

/// The `invalid_id` rule: an id that becomes a file name must be one plain
/// name. `.`, `..` and anything with `/`, `\`, `:` or a NUL is refused. An
/// empty id is left to the handler: it names no other file, and a record may
/// carry one.
pub(crate) fn check_id(id: &str) -> Result<(), &'static str> {
    if id == "." || id == ".." || id.contains(['/', '\\', ':', '\0']) {
        Err("invalid_id")
    } else {
        Ok(())
    }
}

fn id(p: &str) -> Claim {
    Claim::Id(p.to_owned())
}

fn opt_id(p: Option<&String>, out: &mut Vec<Claim>) {
    out.extend(p.map(|v| id(v)));
}

fn scoped(p: &str) -> Claim {
    Claim::Scoped(p.to_owned())
}

fn root(p: &str) -> Claim {
    Claim::Root(p.to_owned())
}

fn review_file(cwd: &str, p: &str) -> Claim {
    Claim::Review {
        cwd: cwd.to_owned(),
        path: p.to_owned(),
        exact: false,
    }
}

fn review_exact(cwd: &str, p: &str) -> Claim {
    Claim::Review {
        cwd: cwd.to_owned(),
        path: p.to_owned(),
        exact: true,
    }
}

/// The claims of `request`, or the code it is refused with outright.
///
/// # Errors
/// A bare refusal code: `local_only` for `daemon.stop` and the `accept`
/// group, `not_absolute` for a
/// room patch whose `cwd` is neither a string nor null, `peer_only` for the
/// `peer` group.
// One arm per group, each saying why it has no claim; merging them would drop that.
#[allow(clippy::match_same_arms)]
pub(crate) fn claims(request: &Request) -> Result<Vec<Claim>, &'static str> {
    match request {
        Request::Git(r) => Ok(git(r)),
        Request::Fs(r) => Ok(fs(r)),
        Request::SpawnEnv(r) => Ok(spawn_env(r)),
        Request::Resume(r) => Ok(resume(r)),
        Request::HarnessEvents(r) => Ok(harness_events(r)),
        Request::Review(r) => Ok(review(r)),
        Request::ReviewSurface(r) => Ok(review_surface(r)),
        Request::Rooms(r) => rooms(r),
        Request::Daemon(r) => daemon(r),
        // Pure string work on the records it is given: no disk is read or
        // written, it only builds argv.
        Request::HarnessArgv(_) => Ok(vec![]),
        Request::Workspaces(r) => Ok(workspaces(r)),
        // The devices group checks its own origin (#977).
        Request::Devices(_) => Ok(vec![]),
        // Only the owner at the local socket may read or change what this
        // daemon accepts (#1208).
        Request::Accept(_) => Err("local_only"),
        // Settings of a Hermes profile under the daemon's own home, named by
        // profile, which becomes a directory name.
        Request::HermesProfile(r) => Ok(hermes_profile(r)),
        // Phase inputs: ids and flags only.
        Request::Phase(_) => Ok(vec![]),
        // Prompt delivery: ids and text, through the gate.
        Request::Delivery(_) => Ok(vec![]),
        // Runner: ids; the spawn uses the stored record's folder, which the
        // room commands above scoped when it was written.
        Request::Runner(r) => Ok(runner(r)),
        // PTY write/resize/redraw/scan: a PTY id only.
        Request::Pty(_) => Ok(vec![]),
        // Hermes work poller: a session id and a profile name.
        Request::HermesActions(r) => Ok(hermes_actions(r)),
        // Log reads: harness and room ids.
        Request::HarnessLog(_) => Ok(vec![]),
        // Room todos: ids and text.
        Request::Todos(_) => Ok(vec![]),
        // Mail and API status: ids only.
        Request::AgentApi(_) => Ok(vec![]),
        Request::Design(r) => Ok(design(r)),
        // The plan-usage report: no input.
        Request::PlanUsage(_) => Ok(vec![]),
        Request::Structured(r) => Ok(structured(r)),
        // The telemetry roll-up: ids only.
        Request::Telemetry(_) => Ok(vec![]),
        // Daemon links: ids and labels; the group checks its own origin.
        Request::Peers(_) => Ok(vec![]),
        // For peer daemons only; `peer_scope` has refused it already.
        Request::Peer(_) => Err("peer_only"),
    }
}

fn git(r: &GitRequest) -> Vec<Claim> {
    match r {
        GitRequest::IsRepo { path }
        | GitRequest::InspectFolder { path }
        | GitRequest::RepoIdentity { path }
        | GitRequest::HeadBranch { path }
        | GitRequest::Status { path }
        | GitRequest::Diff { path }
        | GitRequest::WatchStart { path, .. }
        | GitRequest::HeadWatchStart { path } => vec![scoped(path)],
        GitRequest::ProposeWorktreePath { repo_path, .. } => vec![scoped(repo_path)],
        // A new worktree is made only under the workspace root, and so is
        // the repo it comes from.
        GitRequest::AddWorktree {
            repo_path,
            worktree_path,
            ..
        } => vec![root(repo_path), root(worktree_path)],
        // Reopening an archived room: its folder is stored, so it counts.
        GitRequest::RestoreWorktree {
            repo_path,
            worktree_path,
            ..
        } => vec![scoped(repo_path), scoped(worktree_path)],
        // A watcher id, no path.
        GitRequest::WatchStop { .. } => vec![],
    }
}

fn design(r: &DesignRequest) -> Vec<Claim> {
    match r {
        // Only mints a URL; it reads nothing from the room's folder.
        DesignRequest::PreviewBase { .. } => vec![],
        // These read under the stored room's folder, which must itself be in
        // the remote scope (a room stored at a filesystem root is not). For
        // `fetch` the `path` is relative and the handler checks it with
        // `resolve_under`, so the client names no path to scope.
        DesignRequest::ListEntries { room_id, .. }
        | DesignRequest::WatchStart { room_id, .. }
        | DesignRequest::Fetch { room_id, .. } => vec![Claim::RoomFolder(room_id.clone())],
    }
}

fn structured(r: &StructuredRequest) -> Vec<Claim> {
    match r {
        // These two read a folder from disk and decide about it, so it must
        // be in the remote scope.
        StructuredRequest::FolderTrust { harness_id }
        | StructuredRequest::FolderTrustAccept { harness_id, .. } => {
            vec![Claim::HarnessFolder(harness_id.clone())]
        }
        // A running session: harness ids, option ids and values. And the list
        // of trusted folders and its removal (#1134), which claim no path: the
        // client names none (a `key` is never read as one), and the handler
        // filters the stored rows by the scope. The host-wide question list
        // (#1169, no harness id) is filtered by the handler too.
        StructuredRequest::Attach { .. }
        | StructuredRequest::Detach { .. }
        | StructuredRequest::Permissions { .. }
        | StructuredRequest::PermissionAnswer { .. }
        | StructuredRequest::Questions { .. }
        | StructuredRequest::QuestionAnswer { .. }
        | StructuredRequest::CancelTurn { .. }
        | StructuredRequest::SetConfigOption { .. }
        | StructuredRequest::TrustedFolders
        | StructuredRequest::TrustedFolderRemove { .. } => vec![],
    }
}

fn fs(r: &FsRequest) -> Vec<Claim> {
    match r {
        FsRequest::ListDir { path }
        | FsRequest::ReadFileText { path }
        | FsRequest::ReadImageBytes { path }
        | FsRequest::WriteFileText { path, .. } => vec![scoped(path)],
        // The candidates are not claimed: the handler answers `null` for each
        // one outside every room, so one out-of-scope candidate must not
        // refuse the whole batch.
        FsRequest::ResolvePaths { cwd, .. } => vec![scoped(cwd)],
        FsRequest::PathInRoom { root, path } => vec![scoped(root), scoped(path)],
    }
}

fn spawn_env(r: &SpawnEnvRequest) -> Vec<Claim> {
    match r {
        SpawnEnvRequest::ListHarnessAgents { cwd, .. } => vec![scoped(cwd)],
        // Settings and probes of the daemon's own host are not restricted
        // (design D1); none of these reads a client-supplied path.
        SpawnEnvRequest::SettingsLoad
        | SpawnEnvRequest::SettingsSave { .. }
        | SpawnEnvRequest::DefaultAgentsImport { .. }
        | SpawnEnvRequest::DefaultAgentSet { .. }
        | SpawnEnvRequest::Preview
        | SpawnEnvRequest::ClaudeCliVersion
        | SpawnEnvRequest::OpencodeCliVersion
        | SpawnEnvRequest::HarnessConfigStatus
        | SpawnEnvRequest::Reprobe
        | SpawnEnvRequest::DefaultShell
        | SpawnEnvRequest::DefaultCwd => vec![],
    }
}

fn resume(r: &ResumeRequest) -> Vec<Claim> {
    match r {
        ResumeRequest::OpencodeListSessions { cwd } => vec![scoped(cwd)],
        // `claimed` are session ids compared with state.db rows and
        // `pending` names harnesses: neither is a file name. The profile is.
        ResumeRequest::HermesClaimSession {
            cwd,
            claimed,
            profile,
            ..
        } => {
            let mut out = vec![scoped(cwd)];
            out.extend(claimed.iter().map(|c| id(c)));
            opt_id(profile.as_ref(), &mut out);
            out
        }
        // The session id is joined into `<sid>.jsonl`.
        ResumeRequest::ClaudeTranscriptStat { cwd, session_id } => {
            vec![scoped(cwd), id(session_id)]
        }
        // Session-id lookups in the tools' own stores: an id that names a
        // file (Claude's `<sid>.jsonl`) or a profile directory is checked;
        // opencode's id only keys a database row, the check is cheap.
        ResumeRequest::OpencodeSessionExists { id: sid, .. }
        | ResumeRequest::ClaudeSessionExists { id: sid } => vec![id(sid)],
        ResumeRequest::HermesSessionExists { id: sid, profile } => {
            let mut out = vec![id(sid)];
            opt_id(profile.as_ref(), &mut out);
            out
        }
    }
}

fn harness_events(r: &HarnessEventsRequest) -> Vec<Claim> {
    match r {
        // The session id is joined into `<sid>.jsonl`. `port` makes the
        // daemon connect to a localhost port of the client's choice; that
        // is left for later (docs/skeind-p3-design.md).
        HarnessEventsRequest::ClaudeAttach {
            cwd, session_id, ..
        } => vec![scoped(cwd), id(session_id)],
        // opencode's id only keys a database row, the check is cheap.
        HarnessEventsRequest::OpencodeAttach {
            cwd, session_id, ..
        } => {
            let mut out = vec![scoped(cwd)];
            opt_id(session_id.as_ref(), &mut out);
            out
        }
        // Harness ids of adapters that are already attached.
        HarnessEventsRequest::ClaudeDetach { .. }
        | HarnessEventsRequest::ClaudeReattach { .. }
        | HarnessEventsRequest::OpencodeDetach { .. } => vec![],
    }
}

fn review(r: &ReviewRequest) -> Vec<Claim> {
    match r {
        ReviewRequest::Pending { cwd, .. } | ReviewRequest::DiscoveryStart { cwd, .. } => {
            vec![scoped(cwd)]
        }
        ReviewRequest::Accept { cwd, path, .. } => {
            let mut out = vec![scoped(cwd)];
            if let Some(p) = path {
                // The handler hands `path` to `abs_path` as it is.
                out.push(review_exact(cwd, p));
            }
            out
        }
        ReviewRequest::Reject { cwd, path, .. } => vec![scoped(cwd), review_exact(cwd, path)],
    }
}

fn review_surface(r: &ReviewSurfaceRequest) -> Vec<Claim> {
    match r {
        ReviewSurfaceRequest::Scope { cwd, .. }
        | ReviewSurfaceRequest::SetBase { cwd, .. }
        | ReviewSurfaceRequest::SignoffStatus { cwd, .. }
        | ReviewSurfaceRequest::SetSignoff { cwd, .. } => vec![scoped(cwd)],
        ReviewSurfaceRequest::File { cwd, path, .. }
        | ReviewSurfaceRequest::ImageBytes { cwd, path, .. } => {
            vec![scoped(cwd), review_file(cwd, path)]
        }
        ReviewSurfaceRequest::AddThread { cwd, thread, .. } => {
            let mut out = vec![scoped(cwd)];
            // `NewThread.file_path` (an element thread has one too); a value
            // without it is the handler's to refuse. The handler keys it with
            // `relative_key`, falling back to `norm`; the gate refuses the
            // fallback, so nothing outside the worktree is named.
            // An empty one is stored as it is by the handler: no claim.
            if let Some(Value::String(file)) = thread.get("filePath")
                && !file.is_empty()
            {
                out.push(review_file(cwd, file));
            }
            out
        }
        // The path is only a stored key (never joined or read), and the rest
        // address stored threads and comments by id; an element's root comes
        // from the stored room.
        ReviewSurfaceRequest::MarkViewed { .. }
        | ReviewSurfaceRequest::ElementSeen { .. }
        | ReviewSurfaceRequest::ElementThreads { .. }
        | ReviewSurfaceRequest::Reply { .. }
        | ReviewSurfaceRequest::EditComment { .. }
        | ReviewSurfaceRequest::DeleteComment { .. }
        | ReviewSurfaceRequest::DeleteThread { .. }
        | ReviewSurfaceRequest::ResolveThread { .. } => vec![],
    }
}

fn rooms(r: &RoomsRequest) -> Result<Vec<Claim>, &'static str> {
    match r {
        RoomsRequest::Execute { commands, .. } => {
            let mut out = Vec::new();
            for command in commands {
                room_command(command, &mut out)?;
            }
            Ok(out)
        }
        // Reads and re-checks of stored rooms: no client path.
        RoomsRequest::Load
        | RoomsRequest::Flush
        | RoomsRequest::List
        | RoomsRequest::RecheckGate { .. }
        | RoomsRequest::ConfirmSameRepo { .. } => Ok(vec![]),
    }
}

/// A patch's `cwd`: a string, absent or null (no claim), anything else refused.
fn patch_cwd(fields: &serde_json::Map<String, Value>) -> Result<Option<&str>, &'static str> {
    match fields.get("cwd") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err("not_absolute"),
    }
}

fn room_command(c: &RoomCommand, out: &mut Vec<Claim>) -> Result<(), &'static str> {
    match c {
        RoomCommand::CreateRoom { room } => {
            for h in &room.harnesses {
                harness_ids(h, out);
            }
            out.extend(room.cwd.as_deref().map(root));
            out.extend(room.repo_root.as_deref().map(root));
            out.extend(
                room.harnesses
                    .iter()
                    .filter_map(|h| h.cwd.as_deref())
                    .map(root),
            );
        }
        RoomCommand::RepointRoom { cwd, repo_root, .. } => {
            out.push(root(cwd));
            out.extend(repo_root.as_deref().map(root));
        }
        RoomCommand::AddHarness { harness, .. } => {
            harness_ids(harness, out);
            out.extend(harness.cwd.as_deref().map(scoped));
        }
        // The id is written to the record and read back at spawn, where the
        // tool's own store turns it into a file name.
        RoomCommand::SetShellClaim { session_id, .. } => out.push(id(session_id)),
        // A patch can set the room folder, which RepointRoom would check.
        RoomCommand::PatchRoom { fields, .. } => out.extend(patch_cwd(fields)?.map(root)),
        RoomCommand::PatchHarness { fields, .. } => {
            out.extend(patch_cwd(fields)?.map(scoped));
            // `sessionId` is refused by the handler (daemon-owned).
            if let Some(Value::String(p)) = fields.get("hermesProfile") {
                out.push(id(p));
            }
        }
        // The rest name rooms and harnesses by id and carry no folder.
        RoomCommand::RenameRoom { .. }
        | RoomCommand::ArchiveRoom { .. }
        | RoomCommand::UnarchiveRoom { .. }
        | RoomCommand::ReorderRooms { .. }
        | RoomCommand::CloseHarness { .. }
        | RoomCommand::RestartHarness { .. }
        | RoomCommand::SetHarnessRun { .. }
        | RoomCommand::SetHarnessFrontEnd { .. }
        | RoomCommand::StartShell { .. }
        | RoomCommand::ReleaseShellClaim { .. }
        | RoomCommand::DeleteRoom { .. }
        | RoomCommand::SetRoomRetired { .. }
        | RoomCommand::RenameHarness { .. }
        | RoomCommand::SetActiveHarness { .. }
        | RoomCommand::SetHarnessAgent { .. }
        | RoomCommand::ReorderHarnesses { .. } => {}
    }
    Ok(())
}

/// The ids of a harness record that become file names: the conversation id,
/// the Hermes profile (a directory name) and a shell claim's session id.
fn harness_ids(h: &Harness, out: &mut Vec<Claim>) {
    opt_id(h.session_id.as_ref(), out);
    opt_id(h.hermes_profile.as_ref(), out);
    out.extend(h.shell_claim.as_ref().map(|c| id(&c.session_id)));
}

fn runner(r: &RunnerRequest) -> Vec<Claim> {
    match r {
        // The report is the daemon's `SessionReport` (`mode` capture or
        // replace carries `sessionId`); the id lands in the record.
        RunnerRequest::SessionReport { report, .. } => match report.get("sessionId") {
            Some(Value::String(sid)) => vec![id(sid)],
            _ => vec![],
        },
        // Harness and room ids key rows and entries; `envProfile` names a
        // settings profile, never a path.
        RunnerRequest::EnsureRunning { .. }
        | RunnerRequest::Stop { .. }
        | RunnerRequest::Detach { .. } => vec![],
    }
}

fn hermes_actions(r: &HermesActionsRequest) -> Vec<Claim> {
    match r {
        HermesActionsRequest::Attach {
            session_id,
            hermes_profile,
            ..
        } => {
            let mut out = vec![id(session_id)];
            opt_id(hermes_profile.as_ref(), &mut out);
            out
        }
        HermesActionsRequest::Detach { .. } | HermesActionsRequest::TurnEnd { .. } => vec![],
    }
}

fn hermes_profile(r: &HermesProfileRequest) -> Vec<Claim> {
    match r {
        HermesProfileRequest::EntryPreview { profile }
        | HermesProfileRequest::Inject { profile } => {
            vec![id(profile)]
        }
        HermesProfileRequest::ListProfiles => vec![],
    }
}

/// `browse` checks the root itself (#981); the claim runs the Windows screen
/// before the handler's first look at the disk.
fn workspaces(r: &WorkspacesRequest) -> Vec<Claim> {
    match r {
        WorkspacesRequest::List => vec![],
        WorkspacesRequest::Browse { path } => vec![root(path)],
    }
}

fn daemon(r: &skein_proto::request::DaemonRequest) -> Result<Vec<Claim>, &'static str> {
    use skein_proto::request::DaemonRequest;
    match r {
        // Only the owner at the local socket may stop the daemon (the code
        // `devices.openPairing` uses).
        DaemonRequest::Stop => Err("local_only"),
        // Read-only snapshots.
        DaemonRequest::Status | DaemonRequest::PerfSpans => Ok(vec![]),
    }
}
