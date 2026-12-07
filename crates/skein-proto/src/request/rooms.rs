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
        }
    }
}
