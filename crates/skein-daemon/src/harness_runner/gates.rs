//! What the runner checks before it spawns from a record: the refusals and
//! the plan a passing record turns into. Pure over the rooms it is given.

use std::path::Path;

use skein_proto::rooms::{Harness, Room, RoomGate};

use crate::git::{IdentityCheck, check_identity};
use crate::harness_argv::{ProbeAnswer, SpawnArgv, shell_argv, spawn_argv, uuid_session_id};
use crate::harness_kind::HarnessKind;
use crate::room_gate::{FolderState, folder_state};
use skein_proto::harness_started::StartKind;

/// Why a harness was not spawned. The `code` strings are a wire contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No such harness in that room.
    UnknownHarness,
    /// The room is archived: nothing in it runs.
    RoomArchived,
    /// A kind without a PTY (files, design) or one the daemon does not know.
    NoPty,
    /// The record has no argv.
    NoCmd,
    /// The room's folder does not exist.
    FolderMissing,
    /// The folder holds a different repository than the room recorded.
    RepoMismatch,
    /// The caller expected a different argv than the record now holds.
    StaleRecord,
    /// `run_shell` was given an empty argv: there is nothing to spawn.
    EmptyShellArgv,
    /// The record asks for the harness to stay stopped (#759).
    Stopped,
    /// The daemon is shutting down (#798): nothing starts.
    ShuttingDown,
    /// The harness runs in structured mode (#937): there is no terminal to
    /// attach. Not a failure: the session is started (or already running).
    Structured,
}

impl Refusal {
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::UnknownHarness => "unknown_harness",
            Self::RoomArchived => "room_archived",
            Self::NoPty => "no_pty",
            Self::NoCmd => "no_cmd",
            Self::FolderMissing => "folder_missing",
            Self::RepoMismatch => "repo_mismatch",
            Self::StaleRecord => "stale_record",
            Self::EmptyShellArgv => "empty_shell_argv",
            Self::Stopped => "stopped",
            Self::ShuttingDown => "shutting_down",
            Self::Structured => "structured",
        }
    }

    /// The room gate this refusal is the spawn-time evidence for (#842).
    #[must_use]
    pub fn gate(self) -> Option<RoomGate> {
        match self {
            Self::FolderMissing => Some(RoomGate::MissingFolder),
            Self::RepoMismatch => Some(RoomGate::RepoMismatch),
            _ => None,
        }
    }
}

/// Why `ensure_running` did not return a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnsureError {
    Refused(Refusal),
    /// The spawn itself failed (program missing, sidecar would not start, ...).
    SpawnFailed(String),
}

impl EnsureError {
    /// `spawn_failed` or one of [`Refusal::code`].
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Refused(r) => r.code(),
            Self::SpawnFailed(_) => "spawn_failed",
        }
    }
}

impl std::fmt::Display for EnsureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(r) => f.write_str(r.code()),
            Self::SpawnFailed(e) => write!(f, "spawn_failed: {e}"),
        }
    }
}

impl std::error::Error for EnsureError {}

/// Does the room still want this harness running: it exists, in an
/// unarchived room, and its kind has a PTY?
pub(super) fn lookup<'a>(
    rooms: &'a [Room],
    room_id: &str,
    harness_id: &str,
) -> Result<(&'a Room, &'a Harness, HarnessKind), Refusal> {
    let room = rooms
        .iter()
        .find(|r| r.id == room_id)
        .ok_or(Refusal::UnknownHarness)?;
    let harness = room
        .harnesses
        .iter()
        .find(|h| h.id == harness_id)
        .ok_or(Refusal::UnknownHarness)?;
    if room.archived.is_some() {
        return Err(Refusal::RoomArchived);
    }
    match HarnessKind::from_name(&harness.kind) {
        None | Some(HarnessKind::Files | HarnessKind::Design) => Err(Refusal::NoPty),
        Some(kind) => Ok((room, harness, kind)),
    }
}

/// Whether the records still want `harness_id` to run (reconcile's test).
pub(super) fn wanted(rooms: &[Room], harness_id: &str) -> bool {
    rooms
        .iter()
        .any(|r| r.archived.is_none() && r.harnesses.iter().any(|h| h.id == harness_id))
}

/// Picks a free local port for an opencode v1 spawn (#754).
pub type PortPicker = std::sync::Arc<dyn Fn() -> Result<u16, String> + Send + Sync>;

/// The spawn's reading of the session probe (#846): a failed probe is
/// `Unknown`, never "exists", so a spawn can't emit a resume flag it has no
/// proof for.
pub(super) fn spawn_probe(
    h: &Harness,
    probe: &dyn Fn(&Harness) -> Result<bool, String>,
) -> ProbeAnswer {
    match probe(h) {
        Ok(true) => ProbeAnswer::Exists,
        Ok(false) => ProbeAnswer::Missing,
        Err(e) => {
            tracing::warn!(
                harness = %h.id,
                kind = %h.kind,
                error = %e,
                "harness spawn: session probe failed; will not resume"
            );
            ProbeAnswer::Unknown
        }
    }
}

/// Whether this spawn gets a `--port` of the runner's own picking: an
/// opencode harness in tool mode. The stored `opencode_version` is only the
/// last spawn's result, so it does not decide; a v2 spawn runs a sidecar and
/// the runner drops the picked port afterwards.
fn wants_port(h: &Harness, kind: HarnessKind) -> bool {
    kind == HarnessKind::Opencode && shell_argv(h).is_none()
}

/// The port the spawn result reports: a v2 spawn (a sidecar generation) runs
/// on the sidecar's own port, so the one picked for the argv is not reported.
pub(super) fn reported_port(sidecar_generation: Option<u64>, picked: Option<u16>) -> Option<u16> {
    if sidecar_generation.is_some() {
        None
    } else {
        picked
    }
}

/// Everything a spawn takes from the record.
pub(super) struct SpawnPlan {
    /// The argv derived at spawn time (#752), not the stored `cmd`.
    pub cmd: Vec<String>,
    pub cwd: String,
    pub kind: HarnessKind,
    pub agent: Option<String>,
    /// The session id the record should hold after this spawn (minted, or
    /// the stale one dropped); may differ from the stored one.
    pub session_id: Option<String>,
    pub env_profile: Option<String>,
    pub hermes_profile: Option<String>,
    /// The port picked for this spawn's `--port` (#754); `None` when none was
    /// wanted or the pick failed.
    pub opencode_port: Option<u16>,
    /// What the derived argv does with the conversation (#842).
    pub start: StartKind,
}

impl SpawnPlan {
    /// The spawn gates, in order: a stored argv, folder, repository identity
    /// (an unknown identity passes), then the argv derived from the record
    /// (this is the only step that probes for the session). `request_profile`
    /// beats the record's.
    pub(super) fn from_record(
        room: &Room,
        harness: &Harness,
        kind: HarnessKind,
        request_profile: Option<&str>,
        probe: &dyn Fn(&Harness) -> Result<bool, String>,
        pick_port: &dyn Fn() -> Result<u16, String>,
    ) -> Result<Self, Refusal> {
        // A record never given an argv is not spawnable, whatever it derives.
        harness
            .cmd
            .as_ref()
            .filter(|c| c.first().is_some_and(|p| !p.is_empty()))
            .ok_or(Refusal::NoCmd)?;
        // The harness's own folder, else the room's: what the pane used.
        // A folder whose metadata errors (not "missing") is attempted: the
        // spawn fails as any spawn error does, and no gate is derived from it.
        let cwd = harness
            .cwd
            .clone()
            .or_else(|| room.cwd.clone())
            .filter(|c| folder_state(Path::new(c)) != FolderState::Missing)
            .ok_or(Refusal::FolderMissing)?;
        let repo_dir = room.cwd.as_deref().unwrap_or(&cwd);
        if check_identity(room.repo_identity.as_ref(), Path::new(repo_dir))
            == IdentityCheck::Mismatch
        {
            return Err(Refusal::RepoMismatch);
        }
        // As late as the gates allow: exactly one pick per spawn. A failed
        // pick spawns without `--port` (no telemetry), never refuses.
        let opencode_port = if wants_port(harness, kind) {
            pick_port()
                .inspect_err(|e| {
                    tracing::warn!(
                        harness = %harness.id,
                        error = %e,
                        "harness runner: no free port for opencode; spawning without --port"
                    );
                })
                .ok()
        } else {
            None
        };
        let SpawnArgv {
            cmd,
            session_id,
            start,
        } = spawn_argv(
            harness,
            kind,
            || spawn_probe(harness, &probe),
            opencode_port,
            uuid_session_id,
        )
        .ok_or(Refusal::NoCmd)?;
        Ok(Self {
            opencode_port,
            cmd,
            cwd,
            kind,
            agent: harness.agent.clone(),
            session_id,
            start,
            env_profile: request_profile
                .map(str::to_owned)
                .or_else(|| harness.env_profile.clone()),
            // Trimmed, blank = none: what the work-poller hook path does.
            hermes_profile: harness
                .hermes_profile
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .map(str::to_owned),
        })
    }
}
