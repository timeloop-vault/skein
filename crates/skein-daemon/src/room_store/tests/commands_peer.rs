//! `RoomStore::execute` with a peer daemon's attribution (#1107).

use skein_proto::room_commands::{ClosedByRef, RoomCommand as C};

use super::{Fixture, room};

#[test]
fn archive_room_stores_the_closing_daemon_in_closed_by() {
    let f = Fixture::with_rooms(&[room("r1")]);
    let out = f.execute(
        "a",
        vec![C::ArchiveRoom {
            room_id: "r1".into(),
            closed_by: Some(ClosedByRef {
                room_id: "boss".into(),
                harness_id: Some("bh".into()),
                daemon_id: Some("other-daemon".into()),
            }),
        }],
    );
    assert!(out.refused.is_empty());
    let cb = f.stored_room("r1").closed_by.expect("closed_by is set");
    assert_eq!(cb.daemon_id.as_deref(), Some("other-daemon"));
    assert_eq!(cb.room_id, "boss");
}
