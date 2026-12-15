//! A structured start in a room whose folder is gone (#842).

use skein_proto::rooms::RoomGate;

use super::*;

fn gate(fx: &Fx) -> Option<RoomGate> {
    fx.daemon.rooms.rooms().remove(0).gate
}

#[test]
fn a_structured_start_in_a_missing_folder_gates_the_room_and_retries_when_it_is_back() {
    let (fx, state) = structured_fixture();
    std::fs::remove_dir_all(&fx.work).unwrap();

    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 0, "the session was never started");
    assert_eq!(gate(&fx), Some(RoomGate::MissingFolder));
    assert!(fx.runner().structured_info("h1").is_none());

    std::fs::create_dir_all(&fx.work).unwrap();
    let lifted = crate::room_gate::recheck_gate(&fx.daemon.rooms, "r1").unwrap();
    assert_eq!(lifted, None);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1, "the next pass starts it");
    assert!(fx.runner().structured_live("h1"));
}
