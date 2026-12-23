//! The daemon id in room and harness attribution (#1107).

use super::*;

#[test]
fn attribution_daemon_ids_survive_save_and_load() {
    let (_dir, db) = fresh_db();
    let mut r = room("r1");
    r.created_by = Some(CreatedBy {
        room_id: "director".into(),
        harness_id: "d1".into(),
        prompt_first_line: None,
        base_sha: None,
        daemon_id: Some("creator-daemon".into()),
    });
    r.closed_by = Some(ClosedBy {
        room_id: "director".into(),
        harness_id: Some("d1".into()),
        at: 1_234,
        daemon_id: Some("closer-daemon".into()),
    });
    let mut h = harness("h1");
    h.created_by = Some(HarnessCreatedBy {
        room_id: "director".into(),
        harness_id: Some("d1".into()),
        daemon_id: Some("opener-daemon".into()),
    });
    r.harnesses = vec![h];
    r.active_harness_id = "h1".into();
    db.save_all(&[r]).unwrap();
    let loaded = &db.load_all().unwrap().rooms[0];
    let created = loaded.created_by.as_ref().unwrap();
    assert_eq!(created.daemon_id.as_deref(), Some("creator-daemon"));
    let closed = loaded.closed_by.as_ref().unwrap();
    assert_eq!(closed.daemon_id.as_deref(), Some("closer-daemon"));
    let opened = loaded.harnesses[0].created_by.as_ref().unwrap();
    assert_eq!(opened.daemon_id.as_deref(), Some("opener-daemon"));
}
