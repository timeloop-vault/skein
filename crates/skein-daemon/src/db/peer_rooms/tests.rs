use serde_json::Value;

use super::*;

const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";

fn db() -> (tempfile::TempDir, Database) {
    let dir = tempfile::tempdir().unwrap();
    let db = Database::open(&dir.path().join("skein.db")).unwrap();
    (dir, db)
}

fn summary(id: &str) -> PeerRoomSummary {
    PeerRoomSummary {
        room_id: id.to_owned(),
        name: "name".to_owned(),
        cwd: Some("/w".to_owned()),
        repo_root: Some("/r".to_owned()),
        branch: Some("b".to_owned()),
        archived: true,
        retired: true,
        harness_count: 3,
        created_by: Some(PeerAttribution {
            daemon_id: None,
            room_id: "s9".to_owned(),
            harness_id: Some("h9".to_owned()),
        }),
        lead_harness_id: Some("h1".to_owned()),
        base_sha: Some("abc".to_owned()),
        prompt_first_line: Some("secret prompt".to_owned()),
        lifecycle: "running".to_owned(),
    }
}

fn cache(ids: &[&str]) -> CachedRooms {
    CachedRooms {
        rooms: ids.iter().map(|id| summary(id).into()).collect(),
        has_more: true,
        unreadable_rooms: 2,
        as_of_ms: 42,
    }
}

#[test]
fn a_cached_row_has_only_the_seven_allowed_fields() {
    let row = serde_json::to_value(CachedRoom::from(summary("s1"))).unwrap();
    let Value::Object(row) = row else {
        panic!("{row}");
    };
    let mut keys: Vec<&str> = row.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "archived",
            "branch",
            "createdBy",
            "id",
            "name",
            "repoRoot",
            "retired"
        ]
    );
}

#[test]
fn a_stored_list_reads_back_in_order_until_deleted() {
    let (_dir, db) = db();
    assert_eq!(db.cached_peer_rooms(PEER).unwrap(), None);
    db.store_peer_rooms(PEER, &cache(&["s1"])).unwrap();
    let newer = cache(&["s3", "s1", "s2"]);
    db.store_peer_rooms(PEER, &newer).unwrap();
    assert_eq!(db.cached_peer_rooms(PEER).unwrap(), Some(newer));
    assert_eq!(db.cached_peer_ids().unwrap(), [PEER]);
    db.delete_peer_rooms(PEER).unwrap();
    assert_eq!(db.cached_peer_rooms(PEER).unwrap(), None);
    assert_eq!(db.cached_peer_ids().unwrap(), Vec::<String>::new());
}

#[test]
fn an_unparseable_row_reads_as_no_cache() {
    let (_dir, db) = db();
    for broken in [
        "rooms = 'not json'",
        "rooms = '[{\"id\":\"s1\"}]'",
        "rooms = x'00'",
        "unreadable_rooms = -1",
        "as_of_ms = 'soon'",
    ] {
        db.store_peer_rooms(PEER, &cache(&["s1"])).unwrap();
        db.conn
            .lock()
            .execute(&format!("UPDATE peer_rooms SET {broken}"), [])
            .unwrap();
        assert_eq!(db.cached_peer_rooms(PEER).unwrap(), None, "{broken}");
    }
    assert_eq!(db.cached_peer_ids().unwrap(), [PEER]);
}
