use serde_json::json;
use skein_proto::peer::{PeerPathMatch, PeerRoomSummary};

use super::super::limits::MAX_ROWS;
use super::*;

const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const OWN: &str = "bbbbbbbb-0000-4000-8000-000000000001";

fn summary(id: &str) -> PeerRoomSummary {
    PeerRoomSummary {
        room_id: id.to_owned(),
        name: "name".to_owned(),
        cwd: None,
        repo_root: None,
        branch: None,
        archived: false,
        retired: false,
        harness_count: 1,
        created_by: None,
        lead_harness_id: None,
        base_sha: None,
        prompt_first_line: None,
        lifecycle: "idle".to_owned(),
    }
}

fn listed(rooms: Vec<PeerRoomSummary>) -> PeerRoomList {
    room_list(PeerRoomList {
        rooms,
        has_more: false,
        unreadable_rooms: 4,
    })
}

fn one(change: impl FnOnce(&mut PeerRoomSummary)) -> PeerRoomSummary {
    let mut row = summary("s1");
    change(&mut row);
    listed(vec![row]).rooms.remove(0)
}

fn attributed(daemon_id: Option<&str>, room: &str, harness: Option<&str>) -> PeerAttribution {
    PeerAttribution {
        daemon_id: daemon_id.map(str::to_owned),
        room_id: room.to_owned(),
        harness_id: harness.map(str::to_owned),
    }
}

fn harness(room: &str, id: &str, phase: &str) -> PeerHarness {
    PeerHarness {
        room_id: room.to_owned(),
        room_name: "r\u{202e}oom".to_owned(),
        harness_id: id.to_owned(),
        name: "n".repeat(70),
        kind: "cla\nude".to_owned(),
        agent: Some("\u{200b}".to_owned()),
        phase: phase.to_owned(),
        outstanding_subagents: Some(2),
        outstanding_background_tasks: None,
    }
}

fn path_match(id: &str, cwd: &str, kind: &str) -> PeerPathMatch {
    PeerPathMatch {
        room_id: id.to_owned(),
        name: "a\tb".to_owned(),
        cwd: cwd.to_owned(),
        repo_root: Some("p".repeat(2000)),
        branch: Some("b".repeat(300)),
        archived: false,
        safe_to_remove: false,
        retired: false,
        repo_mismatch: false,
        match_kind: kind.to_owned(),
    }
}

#[test]
fn a_row_with_a_foreign_looking_id_is_dropped_and_said() {
    let rows = ["s2", "other/s1", "h1", "s1", ""].map(summary).to_vec();
    let got = listed(rows);
    let ids: Vec<&str> = got.rooms.iter().map(|r| r.room_id.as_str()).collect();
    assert_eq!(ids, ["s2", "s1"]);
    assert!(got.has_more);
    assert_eq!(got.unreadable_rooms, 4);
    assert!(!listed(vec![summary("s1")]).has_more);
}

#[test]
fn the_rows_are_capped_after_the_bad_ids_and_the_peers_has_more_stays() {
    let mut rows = vec![summary("nope")];
    rows.extend(vec![summary("s1"); MAX_ROWS + 1]);
    let got = listed(rows);
    assert_eq!((got.rooms.len(), got.has_more), (MAX_ROWS, true));
    let kept = room_list(PeerRoomList {
        rooms: Vec::new(),
        has_more: true,
        unreadable_rooms: 0,
    });
    assert!(kept.has_more);
}

#[test]
fn text_is_made_safe_and_capped() {
    let long = "x".repeat(2000);
    let row = one(|r| {
        r.name = format!(" a\nb\u{202e}{long}");
        r.cwd = Some(long.clone());
        r.repo_root = Some(long.clone());
        r.branch = Some(long.clone());
        r.prompt_first_line = Some(long.clone());
    });
    assert_eq!(row.name, format!("a b{}", "x".repeat(61)));
    assert_eq!(row.cwd.unwrap().len(), 1024);
    assert_eq!(row.repo_root.unwrap().len(), 1024);
    assert_eq!(row.branch.unwrap().len(), 200);
    assert_eq!(row.prompt_first_line.unwrap().len(), 200);

    let empty = one(|r| {
        r.name = "\u{200b}".to_owned();
        r.branch = Some("  ".to_owned());
    });
    assert_eq!((empty.name.as_str(), empty.branch), ("", None));
}

#[test]
fn a_base_sha_must_be_hex() {
    let sha = |s: &str| one(|r| r.base_sha = Some(s.to_owned())).base_sha;
    assert_eq!(sha("0aF9").as_deref(), Some("0aF9"));
    for bad in ["", "main", "0a ", &"a".repeat(65)] {
        assert_eq!(sha(bad), None, "{bad:?}");
    }
}

#[test]
fn an_invalid_lead_or_attribution_reads_absent() {
    let lead = |id: &str| one(|r| r.lead_harness_id = Some(id.to_owned())).lead_harness_id;
    assert_eq!(lead("h2").as_deref(), Some("h2"));
    assert_eq!(lead("s2"), None);

    let by = |c: PeerAttribution| one(|r| r.created_by = Some(c)).created_by;
    let good = attributed(None, "s2", Some("h2"));
    assert_eq!(by(good.clone()), Some(good));
    assert_eq!(
        by(attributed(Some(&PEER.to_uppercase()), "s2", None)),
        Some(attributed(Some(PEER), "s2", None))
    );
    for bad in [
        attributed(None, "x", None),
        attributed(None, "s2", Some("s3")),
        attributed(Some("not-a-uuid"), "s2", None),
    ] {
        assert_eq!(by(bad.clone()), None, "{bad:?}");
    }
}

#[test]
fn an_unknown_lifecycle_or_phase_reads_unknown() {
    let lifecycle = |s: &str| one(|r| s.clone_into(&mut r.lifecycle)).lifecycle;
    for known in ["archived", "unknown", "running", "permission"] {
        assert_eq!(lifecycle(known), known);
    }
    assert_eq!(lifecycle("IDLE"), "unknown");

    let got = harness_list(PeerHarnessList {
        harnesses: vec![
            harness("s1", "h1", "waiting"),
            harness("s1", "h2", "archived"),
        ],
        has_more: false,
    });
    let phases: Vec<&str> = got.harnesses.iter().map(|h| h.phase.as_str()).collect();
    assert_eq!(phases, ["waiting", "unknown"]);
    assert!(!got.has_more);
}

#[test]
fn harness_rows_are_checked_like_rooms() {
    let got = harness_list(PeerHarnessList {
        harnesses: vec![
            harness("x", "h1", "idle"),
            harness("s1", "x", "idle"),
            harness("s1", "h1", "idle"),
        ],
        has_more: false,
    });
    assert!(got.has_more);
    let [h] = got.harnesses.as_slice() else {
        panic!("{got:?}");
    };
    assert_eq!(h.room_name, "room");
    assert_eq!(h.name.len(), 64);
    assert_eq!(h.kind, "cla ude");
    assert_eq!(h.agent, None);
}

#[test]
fn a_room_detail_is_cleaned_and_needs_a_valid_id() {
    let detail = |id: &str| PeerRoomDetail {
        room_id: id.to_owned(),
        name: "a\nb".to_owned(),
        cwd: Some("c".repeat(2000)),
        repo_root: None,
        branch: Some("b".repeat(300)),
        created_by: Some(attributed(None, "bad", None)),
        base_sha: Some("zz".to_owned()),
        prompt_first_line: Some("p\rq".to_owned()),
        harnesses: vec![harness("s1", "h1", "nope"), harness("s1", "bad", "idle")],
    };
    assert_eq!(room_detail(detail("other/s1")), None);
    let got = room_detail(detail("s1")).unwrap();
    assert_eq!(got.name, "a b");
    assert_eq!(got.cwd.unwrap().len(), 1024);
    assert_eq!(got.branch.unwrap().len(), 200);
    assert_eq!((got.created_by, got.base_sha), (None, None));
    assert_eq!(got.prompt_first_line.as_deref(), Some("p q"));
    assert_eq!(got.harnesses.len(), 1);
    assert_eq!(got.harnesses[0].phase, "unknown");
}

#[test]
fn a_path_match_that_cannot_be_read_is_dropped_and_said() {
    let listed = |rooms| {
        path_matches(PeerPathMatches {
            rooms,
            has_more: false,
            unreadable_rooms: 1,
        })
    };
    let good = ["cwd", "inside_room", "contains_room"];
    let got = listed(good.map(|k| path_match("s1", "/w", k)).to_vec());
    assert_eq!((got.rooms.len(), got.has_more), (3, false));
    assert_eq!(got.rooms[0].name, "a b");
    assert_eq!(got.rooms[0].repo_root.as_ref().unwrap().len(), 1024);
    assert_eq!(got.rooms[0].branch.as_ref().unwrap().len(), 200);
    for bad in [
        path_match("x", "/w", "cwd"),
        path_match("s1", "/w", "near"),
        path_match("s1", "", "cwd"),
        path_match("s1", " \u{200b}", "cwd"),
    ] {
        let got = listed(vec![bad.clone()]);
        assert!(got.rooms.is_empty() && got.has_more, "{bad:?}");
    }
}

#[test]
fn created_by_is_named_as_seen_from_here() {
    let seen = |daemon: Option<&str>| {
        seen_here(Some(&attributed(daemon, "s2", None)), PEER, OWN)
            .unwrap()
            .daemon_id
    };
    assert_eq!(seen(None).as_deref(), Some(PEER));
    assert_eq!(seen(Some(OWN)), None);
    let third = "cccccccc-0000-4000-8000-000000000003";
    assert_eq!(seen(Some(third)).as_deref(), Some(third));
    assert_eq!(seen_here(None, PEER, OWN), None);
}

#[test]
fn only_a_reply_of_the_right_shape_decodes() {
    let reply = Reply::Json(json!({ "rooms": [], "hasMore": false, "unreadableRooms": 0 }));
    assert!(decode::<PeerRoomList>(reply).is_some());
    assert!(decode::<PeerRoomList>(Reply::Json(json!({ "rooms": [] }))).is_none());
}
