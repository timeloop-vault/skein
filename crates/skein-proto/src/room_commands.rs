//! Intent commands for the room list (#756). A client says what it means
//! (rename, archive, add a harness) and the daemon works out the record.
//! Pure data; the logic lives in `skein-daemon`'s `room_store/commands.rs`.

use serde::{Deserialize, Serialize};

use crate::rooms::{DesiredRun, FrontEnd, Harness, RepoIdentity, Room};

/// Who closed a room, as the caller names it. The daemon adds the time.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ClosedByRef {
    pub room_id: String,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub harness_id: Option<String>,
    /// The daemon of that room (#1107); absent = this daemon.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub daemon_id: Option<String>,
}

/// One intent a client asks the daemon to carry out.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[allow(clippy::large_enum_variant)] // wire type, built once per change; boxing would burden every caller
pub enum RoomCommand {
    /// Whole new room including harnesses, appended. Refused `exists`.
    CreateRoom {
        room: Room,
    },
    RenameRoom {
        room_id: String,
        name: String,
    },
    /// Sets `archived` to the daemon's clock (epoch ms). `closed_by` becomes
    /// `Room.closed_by` with `at` the same ms; `None` clears it. Refused
    /// `already_archived` if the room is archived.
    ArchiveRoom {
        room_id: String,
        #[serde(default)]
        closed_by: Option<ClosedByRef>,
    },
    /// Clears `archived`, `retired` and `closed_by`. Refused `not_archived`.
    UnarchiveRoom {
        room_id: String,
    },
    ReorderRooms {
        room_ids: Vec<String>,
    },
    /// Appends a new harness. Refused `exists` if the id is already in the
    /// room. `activate` also makes it the room's active harness.
    AddHarness {
        room_id: String,
        harness: Harness,
        #[serde(default)]
        activate: bool,
    },
    /// Removes the harness; if it was the active one, the active harness
    /// moves to the first remaining one (or `""`). Refused `absent`.
    CloseHarness {
        room_id: String,
        harness_id: String,
    },
    /// The record half of "Restart harness": back to the tool. Clears
    /// `launch` and `shell_claim`, bumps `restart_gen` by one and resets
    /// `desired_run` to running (#759). Always a change.
    RestartHarness {
        room_id: String,
        harness_id: String,
    },
    /// Sets the harness's desired run state (#759). Refused `unknown_room` /
    /// `absent` like the other harness intents.
    SetHarnessRun {
        room_id: String,
        harness_id: String,
        run: DesiredRun,
    },
    /// Sets the harness's front end (#937). Refused `invalid_front_end` for
    /// `structured` on a kind other than claude; clears `launch` and
    /// `shell_claim` when switching to structured. Carries no
    /// `expectedRevision` (it is never refused as stale); a real change bumps
    /// the room's revision once, like every other write.
    SetHarnessFrontEnd {
        room_id: String,
        harness_id: String,
        front_end: FrontEnd,
    },
    /// The record half of "Enter on an exited pane" (#758): `launch` becomes
    /// `shell` with `argv`, `shell_claim` is cleared, `restart_gen` is bumped
    /// by one and `desired_run` resets to running (as `RestartHarness`).
    /// Refused `invalid_argv` on an empty `argv`, and `invalid_kind` when the
    /// harness is structured or its kind has no PTY. Always a change.
    StartShell {
        room_id: String,
        harness_id: String,
        argv: Vec<String>,
    },
    /// Re-binds a post-exit shell to a CLI the user started in it (#520): sets
    /// `shell_claim` and the harness `session_id` in one write. Refused
    /// `not_in_shell` unless `launch` is a shell, and `invalid_session_id` on
    /// a blank `session_id` (it would clobber the stored one). No change when both already
    /// equal.
    SetShellClaim {
        room_id: String,
        harness_id: String,
        session_id: String,
        #[serde(default)]
        port: Option<u16>,
    },
    /// Clears `shell_claim` only; `session_id` stays. No change when absent.
    ReleaseShellClaim {
        room_id: String,
        harness_id: String,
    },
    /// Removes an archived room for good, like the `RemoveRoom` mutation.
    /// Refused `not_archived` unless the room is archived.
    DeleteRoom {
        room_id: String,
    },
    /// `true` stamps `retired` with the daemon's clock (an already retired room
    /// keeps its stamp), `false` clears it. No change when already so.
    /// Refused `not_archived` when retiring a room that is not archived.
    SetRoomRetired {
        room_id: String,
        retired: bool,
    },
    /// Moves a room to another folder (#164): sets `cwd` and `repo_root`
    /// (always replaced: `None` clears it, for a folder that is no repo), and
    /// `repo_identity` when given (`None` leaves the stored value). Every
    /// harness whose `cwd` equalled the old room `cwd` follows to the new one
    /// and, if it sits in a post-exit shell, returns to its tool (`launch` and
    /// `shell_claim` cleared; session ids are left alone).
    RepointRoom {
        room_id: String,
        cwd: String,
        #[serde(default)]
        repo_root: Option<String>,
        #[serde(default)]
        repo_identity: Option<RepoIdentity>,
    },
    /// Sets the harness's display name.
    RenameHarness {
        room_id: String,
        harness_id: String,
        name: String,
    },
    /// Sets the room's active harness. Refused `unknown_harness` when the
    /// harness is not in that room. No change when already active.
    SetActiveHarness {
        room_id: String,
        harness_id: String,
    },
    /// `None` = the tool's own default. Takes effect at the next spawn.
    SetHarnessAgent {
        room_id: String,
        harness_id: String,
        #[serde(default)]
        agent: Option<String>,
    },
    ReorderHarnesses {
        room_id: String,
        harness_ids: Vec<String>,
    },
    /// Field-level patch of room-level fields under optimistic concurrency:
    /// `expected_revision` must be the room's revision when the batch began.
    /// Top-level JSON merge; a `null` removes the key.
    PatchRoom {
        room_id: String,
        expected_revision: u64,
        fields: serde_json::Map<String, serde_json::Value>,
    },
    /// As `PatchRoom`, for one harness record.
    PatchHarness {
        room_id: String,
        harness_id: String,
        expected_revision: u64,
        fields: serde_json::Map<String, serde_json::Value>,
    },
}

/// A command the daemon did not carry out; `index` is into the sent array.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefusedCommand {
    pub index: usize,
    pub reason: String,
}

/// A room's revision after a batch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RoomRevision {
    pub room_id: String,
    pub revision: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomsExecuteOutcome {
    pub refused: Vec<RefusedCommand>,
    /// Revision of every room this batch touched, after the batch.
    pub revisions: Vec<RoomRevision>,
}

#[cfg(test)]
mod tests;
