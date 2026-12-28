//! The owner side, through the dispatcher as a linked daemon asks it.

use std::sync::Arc;

use serde_json::Value;
use skein_proto::request::PeerRequest;
use skein_proto::{Reply, Request};
use tempfile::TempDir;

use super::limits::{MAX_PATH_BYTES, MAX_ROW_BYTES, cap_rows};
use crate::agent_api::tests::{harness, room, save};
use crate::db::{CreatedBy, HarnessMessageRow, Room};
use crate::dispatch::test_support::test_dispatcher;
use crate::dispatch::{Dispatcher, RequestContext};
use crate::tool_groups::ToolGroups;

const PEER: &str = "0b6c1f3e-0000-4000-8000-000000000001";
const OTHER_PEER: &str = "0b6c1f3e-0000-4000-8000-000000000002";

struct Rig {
    _data: TempDir,
    d: Arc<Dispatcher>,
}

fn rig(rooms: &[Room]) -> Rig {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    save(&d.db, rooms);
    Rig { _data: data, d }
}

impl Rig {
    async fn ask_as(&self, daemon: &str, request: PeerRequest) -> Result<Value, String> {
        let ctx = RequestContext::peer(Some(1), daemon.to_owned(), Some("cred".to_owned()));
        let request = Request::Peer(request);
        let reply = self.d.dispatch_with(ctx, request, None).await?;
        let Reply::Json(v) = reply else {
            panic!("not a JSON reply");
        };
        Ok(v)
    }

    async fn ask(&self, request: PeerRequest) -> Result<Value, String> {
        self.ask_as(PEER, request).await
    }
}

fn get(id: &str) -> PeerRequest {
    PeerRequest::GetRoom {
        room_id: id.to_owned(),
    }
}

fn harnesses(id: Option<&str>) -> PeerRequest {
    PeerRequest::ListHarnesses {
        room_id: id.map(str::to_owned),
    }
}

fn find(path: &str) -> PeerRequest {
    PeerRequest::FindRoomsForPath {
        path: path.to_owned(),
    }
}

fn every_request() -> [PeerRequest; 4] {
    [
        PeerRequest::ListRooms {},
        get("s1"),
        harnesses(None),
        find("/w/a"),
    ]
}

fn in_folder(id: &str, cwd: &str) -> Room {
    let mut r = room(id, vec![harness(&format!("h{id}"), "claude", "main")]);
    r.cwd = Some(cwd.to_owned());
    r
}

fn archived(mut r: Room) -> Room {
    r.archived = Some(1_000);
    r
}

fn forbidden_key(v: &Value) -> Option<&str> {
    const FORBIDDEN: [&str; 6] = [
        "signoff",
        "sessionId",
        "session_id",
        "lastStatus",
        "last_status",
        "url",
    ];
    match v {
        Value::Object(map) => map.iter().find_map(|(k, v)| {
            FORBIDDEN
                .contains(&k.as_str())
                .then_some(k.as_str())
                .or_else(|| forbidden_key(v))
        }),
        Value::Array(items) => items.iter().find_map(forbidden_key),
        _ => None,
    }
}

/// A room with everything a reply must not carry.
fn secretive() -> Rig {
    let mut r = in_folder("s1", "/w/a");
    r.harnesses[0].session_id = Some("conversation".to_owned());
    r.created_by = Some(CreatedBy {
        room_id: "s2".to_owned(),
        harness_id: "h2".to_owned(),
        prompt_first_line: Some("fix it".to_owned()),
        base_sha: Some("abc123".to_owned()),
        daemon_id: Some(OTHER_PEER.to_owned()),
    });
    let rig = rig(&[r, in_folder("s2", "/w/b")]);
    rig.d
        .db
        .set_review_signoff("s1", "abc123", None, Some("fine"), 1)
        .unwrap();
    rig.d
        .db
        .insert_harness_message(&HarnessMessageRow {
            id: "m1".to_owned(),
            room_id: "s2".to_owned(),
            harness_id: "hs2".to_owned(),
            from_room_id: "s1".to_owned(),
            from_harness_id: Some("hs1".to_owned()),
            body: "status: done".to_owned(),
            created_ms: 1,
            read_ms: None,
            from_daemon_id: None,
            sent_ms: None,
            from_room_name: None,
            from_harness_name: None,
            notice: None,
            about_message_id: None,
        })
        .unwrap();
    for daemon in [PEER, OTHER_PEER] {
        rig.d
            .db
            .insert_harness_message(&HarnessMessageRow {
                id: format!("from-{daemon}"),
                room_id: "s2".to_owned(),
                harness_id: "hs2".to_owned(),
                from_room_id: "s1".to_owned(),
                body: "status: theirs".to_owned(),
                created_ms: 2,
                from_daemon_id: Some(daemon.to_owned()),
                ..Default::default()
            })
            .unwrap();
    }
    rig
}

async fn assert_clean(request: PeerRequest, rows: &str) {
    let reply = secretive().ask(request).await.unwrap();
    assert!(!reply[rows].as_array().unwrap().is_empty(), "{reply}");
    assert_eq!(forbidden_key(&reply), None, "{reply}");
}

#[tokio::test(flavor = "multi_thread")]
async fn list_rooms_carries_no_forbidden_key() {
    assert_clean(PeerRequest::ListRooms {}, "rooms").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn get_room_carries_no_forbidden_key() {
    assert_clean(get("s1"), "harnesses").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn list_harnesses_carries_no_forbidden_key() {
    assert_clean(harnesses(None), "harnesses").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn find_rooms_for_path_carries_no_forbidden_key() {
    assert_clean(find("/w/a"), "rooms").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn list_rooms_has_every_room_in_the_local_order_and_the_stored_attribution() {
    let mut retired = archived(in_folder("s3", "/w/c"));
    retired.retired = Some(2_000);
    let mut child = in_folder("s2", "/w/b");
    child.created_by = Some(CreatedBy {
        room_id: "s1".to_owned(),
        harness_id: "hs1".to_owned(),
        prompt_first_line: None,
        base_sha: None,
        daemon_id: None,
    });
    let rig = rig(&[in_folder("s1", "/w/a"), retired, child]);
    let reply = rig.ask(PeerRequest::ListRooms {}).await.unwrap();
    let rooms = reply["rooms"].as_array().unwrap();
    let ids: Vec<&str> = rooms
        .iter()
        .map(|r| r["roomId"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["s2", "s1", "s3"]);
    assert_eq!(reply["hasMore"], false);
    assert_eq!(rooms[0]["leadHarnessId"], "hs2");
    assert_eq!(rooms[0]["harnessCount"], 1);
    assert_eq!(rooms[0]["lifecycle"], "unknown");
    assert_eq!(rooms[2]["lifecycle"], "archived");
    assert_eq!(rooms[0]["createdBy"]["roomId"], "s1");
    assert!(rooms[0]["createdBy"].get("daemonId").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn list_harnesses_skips_archived_rooms() {
    let rig = rig(&[in_folder("s1", "/w/a"), archived(in_folder("s2", "/w/b"))]);
    let reply = rig.ask(harnesses(None)).await.unwrap();
    assert_eq!(reply["harnesses"].as_array().unwrap().len(), 1);
    assert_eq!(reply["harnesses"][0]["harnessId"], "hs1");
    assert_eq!(reply["hasMore"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_room_is_never_safe_to_remove() {
    let rig = rig(&[
        in_folder("s1", "/w/a"),
        archived(in_folder("s2", "/w/a/sub")),
    ]);
    let reply = rig.ask(find(" /w/a ")).await.unwrap();
    let rows = reply["rooms"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["match"], "cwd");
    assert_eq!(rows[0]["safeToRemove"], false);
    assert_eq!(rows[1]["match"], "contains_room");
    assert_eq!(rows[1]["safeToRemove"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_missing_or_archived_room_is_named_by_a_bare_code() {
    let rig = rig(&[archived(in_folder("s1", "/w/a"))]);
    for (request, code) in [
        (get("s1"), "archived"),
        (harnesses(Some("s1")), "archived"),
        (get("s9"), "not_found"),
        (harnesses(Some("s9")), "not_found"),
    ] {
        assert_eq!(rig.ask(request).await, Err(code.to_owned()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn malformed_ids_and_paths_are_refused() {
    let rig = rig(&[]);
    let qualified = format!("{PEER}/s1");
    for id in ["", "h1", "s123456", " s1", qualified.as_str()] {
        for request in [get(id), harnesses(Some(id))] {
            assert_eq!(rig.ask(request).await, Err("invalid_id".to_owned()), "{id}");
        }
    }
    let long = "/".repeat(MAX_PATH_BYTES + 1);
    for path in ["", "  ", long.as_str()] {
        assert_eq!(rig.ask(find(path)).await, Err("invalid_path".to_owned()));
    }
    assert!(rig.ask(find(&long[1..])).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_directory_group_off_disables_every_listing() {
    let rig = rig(&[in_folder("s1", "/w/a")]);
    let state = rig.d.agent_api.as_ref().unwrap();
    *state.test_tool_groups.lock() = Some(ToolGroups {
        directory: false,
        ..ToolGroups::default()
    });
    for request in every_request() {
        assert_eq!(rig.ask(request).await, Err("listing_disabled".to_owned()));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_thirty_first_request_in_a_minute_is_capped_for_that_peer_only() {
    let rig = rig(&[in_folder("s1", "/w/a")]);
    for request in every_request().iter().cycle().take(30) {
        rig.ask(request.clone()).await.unwrap();
    }
    for request in every_request() {
        assert_eq!(rig.ask(request).await, Err("peer_cap".to_owned()));
    }
    assert!(rig.ask_as(OTHER_PEER, get("s1")).await.is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn more_than_500_rooms_are_cut_to_500() {
    let rooms: Vec<Room> = (0..501)
        .map(|i| room(&format!("s{i}"), Vec::new()))
        .collect();
    let reply = rig(&rooms).ask(PeerRequest::ListRooms {}).await.unwrap();
    assert_eq!(reply["rooms"].as_array().unwrap().len(), 500);
    assert_eq!(reply["hasMore"], true);
}

#[test]
fn rows_past_one_mebibyte_are_dropped_and_none_overtakes() {
    // Each row serializes to its length and two quotes.
    let half = "a".repeat(MAX_ROW_BYTES / 2 - 2);
    let exact = vec![half.clone(), half.clone()];
    assert_eq!(cap_rows(exact.clone()), (exact.clone(), false));
    let mut over = exact.clone();
    over.push(String::new());
    assert_eq!(cap_rows(over), (exact, true));
    let big = "a".repeat(MAX_ROW_BYTES);
    let blocked = vec![half.clone(), big, "small".to_owned()];
    assert_eq!(cap_rows(blocked), (vec![half], true));
}
