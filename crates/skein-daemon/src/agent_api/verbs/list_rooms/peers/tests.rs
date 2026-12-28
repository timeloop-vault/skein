//! The peer rows' filters and paging, without a network.

use skein_proto::peer::PeerAttribution;

use super::*;
use crate::agent_api::tests::{agent_api_state, fixture};

const PEER: &str = "0b6c1f3e-0000-4000-8000-000000000001";
const OWN: &str = "0b6c1f3e-0000-4000-8000-000000000002";

fn attribution(daemon_id: Option<&str>) -> PeerAttribution {
    PeerAttribution {
        daemon_id: daemon_id.map(str::to_owned),
        room_id: "s1".to_owned(),
        harness_id: Some("h1".to_owned()),
    }
}

fn cached(id: &str, created_by: Option<PeerAttribution>, archived: bool) -> CachedRoom {
    CachedRoom {
        id: id.to_owned(),
        name: id.to_owned(),
        repo_root: None,
        branch: None,
        created_by,
        archived,
        retired: false,
    }
}

fn query<'a>() -> Query<'a> {
    Query {
        include_archived: true,
        include_retired: false,
        mine: None,
        caller_room: "s1",
        lifecycle: None,
        limit: 2,
        summary: false,
    }
}

fn run(query: &Query<'_>, since: Option<&str>) -> (Vec<RoomSummary>, bool) {
    let f = fixture();
    let state = agent_api_state(&f);
    let peer = DaemonRef {
        id: PEER.to_owned(),
        host_name: "peer".to_owned(),
    };
    let origin = Origin {
        state: &state,
        peer: &peer,
        own_id: OWN,
    };
    let rows = [
        cached("s5", Some(attribution(Some(OWN))), false),
        // The peer's own room `s1`, not ours.
        cached("s4", Some(attribution(None)), false),
        cached("s3", None, false),
        cached("s2", Some(attribution(Some(OWN))), true),
    ];
    let rows = rows.into_iter().map(|r| origin.cached(r)).collect();
    let (rows, more) = page(rows, query, OWN, since).unwrap();
    (rows.into_iter().map(|r| r.out).collect(), more)
}

fn ids(rooms: &[RoomSummary]) -> Vec<String> {
    rooms.iter().map(|r| r.room_id.replace(PEER, "p")).collect()
}

#[test]
fn pages_to_the_end_with_qualified_cursors() {
    let (rooms, more) = run(&query(), None);
    assert_eq!(
        (ids(&rooms), more),
        (vec!["p/s5".into(), "p/s4".into()], true)
    );
    let (rooms, more) = run(&query(), Some(&format!("{PEER}/s4")));
    assert_eq!(
        (ids(&rooms), more),
        (vec!["p/s3".into(), "p/s2".into()], false)
    );
}

#[test]
fn mine_needs_this_daemon_and_this_room() {
    let q = Query {
        mine: Some("s1"),
        ..query()
    };
    assert_eq!(ids(&run(&q, None).0), ["p/s5", "p/s2"]);
}

#[test]
fn a_creator_is_named_as_seen_from_here() {
    let rooms = run(&query(), None).0;
    let by = |i: usize| rooms[i].created_by.clone().unwrap().room_id;
    assert_eq!(by(0), "s1", "ours is bare");
    assert_eq!(by(1), format!("{PEER}/s1"), "the peer's own is qualified");
}

#[test]
fn a_cached_row_is_stale_and_only_archived_or_unknown() {
    let lifecycle = ["archived".to_owned()];
    let q = Query {
        lifecycle: Some(&lifecycle),
        ..query()
    };
    let (rooms, _) = run(&q, None);
    assert_eq!(ids(&rooms), ["p/s2"]);
    assert!(rooms[0].stale);
    assert_eq!(rooms[0].harness_count, None);
}
