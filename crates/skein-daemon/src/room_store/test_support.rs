//! Test helpers for callers outside the store's own tests.

use skein_proto::room_commands::{RoomCommand, RoomsExecuteOutcome};

use super::RoomStore;

impl RoomStore {
    /// `execute` for a fixture: panics when the store errors or refuses any
    /// command, so a fixture that did not land cannot pass unnoticed.
    pub(crate) fn execute_ok(
        &self,
        origin: &str,
        commands: Vec<RoomCommand>,
    ) -> RoomsExecuteOutcome {
        let out = self.execute(origin, commands).unwrap();
        assert!(out.refused.is_empty(), "{:?}", out.refused);
        out
    }
}
