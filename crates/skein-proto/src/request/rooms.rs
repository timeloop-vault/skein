//! Room persistence requests: `db_load_rooms`, `rooms_apply`,
//! `rooms_execute`, `rooms_flush`, and the read-only `list` (#800).

use serde::{Deserialize, Serialize};

use crate::room_commands::RoomCommand;
use crate::room_mutations::RoomMutation;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum RoomsRequest {
    /// `db_load_rooms`.
    Load,
    /// `rooms_apply`.
    Apply {
        client_id: String,
        mutations: Vec<RoomMutation>,
    },
    /// `rooms_execute`.
    Execute {
        client_id: String,
        commands: Vec<RoomCommand>,
    },
    /// `rooms_flush`.
    Flush,
    /// Every stored room, archived and retired included, read-only: no boot
    /// preparation, no persist (#800; the app's open-request resolution).
    List,
    /// Look at the room's folder now and store the verdict (#842). The reply
    /// is the room's resulting gate (`null` = not gated); an unknown room is
    /// refused `unknown_room`.
    RecheckGate { room_id: String },
    /// The reviewer's "it's the same repo" (#842): store the folder's identity
    /// as the room's `repoIdentity`, clear the gate and re-derive `repoRoot`.
    /// Replies like `recheckGate`. Refused `unknown_room`, `folder_missing`
    /// (no such folder) or `not_storable` (not a repo, no commits, or
    /// shallow); nothing changes then.
    ConfirmSameRepo { room_id: String },
}

impl RoomsRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Apply { .. } => "apply",
            Self::Execute { .. } => "execute",
            Self::Flush => "flush",
            Self::List => "list",
            Self::RecheckGate { .. } => "recheckGate",
            Self::ConfirmSameRepo { .. } => "confirmSameRepo",
        }
    }
}
