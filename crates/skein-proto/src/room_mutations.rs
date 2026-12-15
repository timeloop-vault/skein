//! The room change events (#729). A client sends room commands
//! ([`crate::room_commands`]); the daemon applies them and broadcasts
//! [`RoomsChanged`]. Pure data; the logic lives in `skein-daemon`.

use serde::{Deserialize, Serialize};

use crate::rooms::Room;

/// Name of the event [`RoomsChanged`] is broadcast on.
pub const ROOMS_CHANGED_EVENT: &str = "skein://rooms-changed";

/// The resulting state after a batch; idempotent to apply.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[allow(clippy::large_enum_variant)] // wire type, built once per change; boxing would burden every caller
pub enum RoomChange {
    /// Full room after the change (create, update, any harness change).
    RoomPut {
        room: Room,
    },
    RoomRemoved {
        room_id: String,
    },
    /// Full order of all rooms after the change.
    RoomsOrder {
        room_ids: Vec<String>,
    },
}

/// Event payload; `origin` is the client id of the sender.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomsChanged {
    pub origin: String,
    pub changes: Vec<RoomChange>,
    /// Stamped by the daemon's event sink; 0 before stamping.
    #[serde(default)]
    pub seq: u64,
}

#[cfg(test)]
mod tests;
