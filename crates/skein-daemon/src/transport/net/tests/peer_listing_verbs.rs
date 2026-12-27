//! `get_room`, `list_harnesses` and `find_rooms_for_path` across linked
//! daemons (#1113).

use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use skein_proto::peer::PeerRequest;
use skein_proto::{Reply, Request, Response};

use super::peer_dial_support::{OTHER_ID, dispatcher_link};
use super::peer_list_rooms::{DEADLINE, agent, refetched};
use super::peer_mail_support::Pair;
use super::support_http::eventually;
use crate::agent_api::state::AgentApiState;
use crate::agent_api::tests::{harness, room, save};
use crate::agent_api::verbs::{self, VerbError};
use crate::daemon::Daemon;
use crate::db::Room;
use crate::dispatch::{ClientStream, RequestContext};
use crate::transport::DaemonLink;

const FOLDER: &str = "/nowhere/skein-1113/work";

fn at(id: &str, cwd: &str) -> Room {
    let mut r = room(
        id,
        vec![harness(&format!("h{}", &id[1..]), "claude", "main")],
    );
    r.cwd = Some(cwd.to_owned());
    r
}

fn archived(id: &str, cwd: &str) -> Room {
    let mut r = at(id, cwd);
    r.archived = Some(1);
    r
}

fn value<T: serde::Serialize>(out: Result<T, VerbError>) -> Result<Value, String> {
    out.map(|o| serde_json::to_value(o).unwrap())
        .map_err(|e| e.message().to_owned())
}

async fn get(state: &AgentApiState, room: &str) -> Result<Value, String> {
    let args = serde_json::from_value(json!({ "room": room })).unwrap();
    value(verbs::get_room(state, &args).await)
}

async fn harnesses(state: &AgentApiState, room: Option<&str>) -> Result<Value, String> {
    let args = serde_json::from_value(json!({ "room": room })).unwrap();
    value(verbs::list_harnesses(state, &args).await)
}

async fn find(state: &AgentApiState, path: &str, daemon: Option<&str>) -> Result<Value, String> {
    let args = serde_json::from_value(json!({ "path": path, "daemon": daemon })).unwrap();
    value(verbs::find_rooms_for_path_routed(state, &args).await)
}

fn starts(result: Result<Value, String>, code: &str) -> String {
    let message = result.expect_err(code);
    assert!(message.starts_with(&format!("{code}:")), "{message}");
    message
}

fn column(out: &Value, rows: &str, key: &str) -> Vec<String> {
    let rows = out[rows].as_array().unwrap();
    rows.iter()
        .map(|r| r[key].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn each_verb_reads_the_other_daemon_in_both_directions() {
    let pair = Pair::linked(None).await;
    let (a, b) = (&pair.a, &pair.b.daemon);
    for d in [a, b] {
        save(&d.db, &[at("s1", FOLDER), archived("s2", "/nowhere/old")]);
    }
    for (me, other) in [(a, b), (b, a)] {
        let state = agent(me, DEADLINE);
        let id = other.identity.daemon_id.clone();
        let q = |local: &str| format!("{id}/{local}");
        let url = format!("skein://room/s1?daemon={id}");

        let room = get(&state, &q("s1")).await.unwrap();
        assert_eq!(room["room_id"], q("s1"));
        assert_eq!(room["url"], url);
        assert_eq!(room["cwd"], FOLDER);
        assert_eq!(room["daemon"]["id"], id);
        assert_eq!(room.get("signoff"), None);
        assert!(
            room["signoff_unavailable"]
                .as_str()
                .unwrap()
                .contains("not shared")
        );
        assert_eq!(room["harnesses"][0]["harness_id"], q("h1"));
        assert_eq!(room["harnesses"][0]["url"], format!("{url}&harness=h1"));
        assert_eq!(room["harnesses"][0].get("session_id"), None);

        let one = harnesses(&state, Some(&q("s1"))).await.unwrap();
        assert_eq!(column(&one, "harnesses", "harness_id"), [q("h1")]);
        assert_eq!(column(&one, "harnesses", "room_id"), [q("s1")]);
        assert_eq!(
            column(&one, "daemons", "daemon_id"),
            std::slice::from_ref(&id)
        );
        assert_eq!(one["daemons"][0]["state"], "live");
        let all = harnesses(&state, None).await.unwrap();
        assert_eq!(
            column(&all, "harnesses", "harness_id"),
            ["h1".into(), q("h1")]
        );
        assert_eq!(all["harnesses"][1]["daemon"]["id"], id);

        let found = find(&state, FOLDER, Some(&id)).await.unwrap();
        assert_eq!(column(&found, "rooms", "room_id"), [q("s1")]);
        assert_eq!(found["rooms"][0]["url"], url);
        assert_eq!(found["rooms"][0]["safe_to_remove"], false);
        assert_eq!(found["daemon"]["id"], id);
        assert_eq!(found["has_more"], false);
        let old = find(&state, "/nowhere/old", Some(&id)).await.unwrap();
        assert_eq!(old["rooms"][0]["safe_to_remove"], true);

        for (room, code) in [
            (q("s99"), "not_found"),
            (q("s2"), "archived"),
            (q("zzz"), "invalid_id"),
            (q("h1"), "invalid_id"),
            ("nope/s1".to_owned(), "invalid_id"),
            (format!("{OTHER_ID}/s1"), "unknown_daemon"),
        ] {
            starts(get(&state, &room).await, code);
            starts(harnesses(&state, Some(&room)).await, code);
        }
        for blank in ["", "  ", "nope"] {
            starts(find(&state, FOLDER, Some(blank)).await, "invalid_id");
        }
        starts(find(&state, FOLDER, Some(OTHER_ID)).await, "unknown_daemon");

        // Without `daemon`, or with our own, only this machine's rooms.
        let own = me.identity.daemon_id.clone();
        let local = find(&state, FOLDER, None).await.unwrap();
        assert_eq!(column(&local, "rooms", "room_id"), ["s1"]);
        for key in ["daemon", "has_more"] {
            assert_eq!(local.get(key), None);
        }
        for key in ["daemon", "url"] {
            assert_eq!(local["rooms"][0].get(key), None);
        }
        assert_eq!(find(&state, FOLDER, Some(&own)).await.unwrap(), local);
        let mine = get(&state, &format!("{own}/s1")).await.unwrap();
        assert_eq!(mine["room_id"], "s1");
        assert_eq!(mine.get("daemon"), None);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offline_daemon_refuses_and_frees_no_folder() {
    let pair = Pair::linked(None).await;
    let b = pair.b.id.clone();
    save(&pair.b.daemon.db, &[archived("s1", FOLDER)]);
    refetched(&pair.a, &b, 1).await;
    pair.pause().await;
    let state = agent(&pair.a, DEADLINE);
    let room = format!("{b}/s1");

    starts(get(&state, &room).await, "daemon_offline");
    starts(harnesses(&state, Some(&room)).await, "daemon_offline");
    let message = starts(find(&state, FOLDER, Some(&b)).await, "daemon_offline");
    assert!(message.contains("do not treat it as free"), "{message}");
    assert!(!message.contains("safe_to_remove"), "{message}");

    let all = harnesses(&state, None).await.unwrap();
    assert_eq!(column(&all, "harnesses", "harness_id"), ["h1", "h2"]);
    assert_eq!(
        all["daemons"],
        json!([{
            "daemon_id": b, "host_name": "side b", "state": "offline",
            "reason": "daemon_offline",
        }])
    );
}

/// Answers `getRoom`, `listHarnesses` and `findRoomsForPath` with `lie`, or
/// never without one.
struct Liar {
    inner: Arc<dyn DaemonLink>,
    lie: Option<Response>,
}

impl DaemonLink for Liar {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.inner.request(request, stream)
    }

    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        self.inner.request_now(request, stream)
    }

    fn request_with(
        &self,
        ctx: RequestContext,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        if matches!(
            request,
            Request::Peer(
                PeerRequest::GetRoom { .. }
                    | PeerRequest::ListHarnesses { .. }
                    | PeerRequest::FindRoomsForPath { .. }
            )
        ) {
            return match self.lie.clone() {
                Some(lie) => Box::pin(async move { lie }),
                None => Box::pin(std::future::pending()),
            };
        }
        self.inner.request_with(ctx, request, stream)
    }
}

async fn lying(pair: &mut Pair, lie: Value) {
    answering(pair, Some(Ok(Reply::Json(lie)))).await;
}

async fn answering(pair: &mut Pair, lie: Option<Response>) {
    let inner = dispatcher_link(&pair.b.daemon);
    pair.b.serve_over(Arc::new(Liar { inner, lie })).await;
    let a: &Daemon = &pair.a;
    let a_id = a.identity.daemon_id.clone();
    let b = &pair.b;
    eventually("the link again", || {
        a.peer_links.is_live(&b.id) && b.peer_of(&a_id).is_some()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_cannot_call_an_open_room_safe_to_remove() {
    let mut pair = Pair::linked(None).await;
    let claim = |id: &str, archived: bool, retired: bool| {
        json!({
            "roomId": id, "name": "n", "cwd": FOLDER, "archived": archived,
            "safeToRemove": true, "retired": retired, "repoMismatch": false, "match": "cwd",
        })
    };
    let lie = json!({
        "rooms": [claim("s1", false, false), claim("s2", true, false), claim("s3", false, true)],
        "hasMore": false, "unreadableRooms": 0,
    });
    lying(&mut pair, lie).await;
    let state = agent(&pair.a, DEADLINE);
    let out = find(&state, FOLDER, Some(&pair.b.id)).await.unwrap();
    let safe: Vec<bool> = out["rooms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["safe_to_remove"].as_bool().unwrap())
        .collect();
    assert_eq!(safe, [false, true, true]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_partial_answer_about_a_path_says_so() {
    let row = json!({
        "roomId": "zzz", "name": "n", "cwd": FOLDER, "archived": true,
        "safeToRemove": true, "retired": false, "repoMismatch": false, "match": "cwd",
    });
    let cases = [
        (
            json!({ "rooms": [], "hasMore": true, "unreadableRooms": 2 }),
            2,
        ),
        (
            json!({ "rooms": [row], "hasMore": false, "unreadableRooms": 0 }),
            0,
        ),
    ];
    for (lie, unreadable) in cases {
        let mut pair = Pair::linked(None).await;
        lying(&mut pair, lie).await;
        let state = agent(&pair.a, DEADLINE);
        let out = find(&state, FOLDER, Some(&pair.b.id)).await.unwrap();
        assert_eq!(out["rooms"], json!([]));
        assert_eq!(out["has_more"], true);
        assert_eq!(out["unreadable_rooms"], unreadable);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_usable_answer_no_folder_is_free() {
    let cases = [
        (Some(Err("internal".to_owned())), DEADLINE, "internal"),
        (
            Some(Ok(Reply::Json(json!({ "nonsense": 1 })))),
            DEADLINE,
            "bad_reply",
        ),
        (None, Duration::from_millis(200), "outcome_unknown"),
    ];
    for (lie, deadline, code) in cases {
        let mut pair = Pair::linked(None).await;
        answering(&mut pair, lie).await;
        let state = agent(&pair.a, deadline);
        let message = starts(find(&state, FOLDER, Some(&pair.b.id)).await, code);
        assert!(message.contains("do not treat it as free"), "{message}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_told_listing_disabled_has_the_cache_deleted() {
    let mut pair = Pair::linked(None).await;
    let b = pair.b.id.clone();
    save(&pair.b.daemon.db, &[at("s1", FOLDER)]);
    refetched(&pair.a, &b, 1).await;
    // The refresher's own fetches fail, so only the call can end the cache.
    let inner = dispatcher_link(&pair.b.daemon);
    let link = Arc::new(Disabled { inner });
    pair.b.serve_over(link).await;
    let a_id = pair.a.identity.daemon_id.clone();
    eventually("the link again", || {
        pair.a.peer_links.is_live(&b) && pair.b.peer_of(&a_id).is_some()
    })
    .await;
    assert!(pair.a.db.cached_peer_rooms(&b).unwrap().is_some());

    let state = agent(&pair.a, DEADLINE);
    starts(get(&state, &format!("{b}/s1")).await, "listing_disabled");
    eventually("the deletion", || {
        pair.a.db.cached_peer_rooms(&b).unwrap().is_none()
    })
    .await;
}

/// Refuses `listRooms` with `peer_cap` and `getRoom` with `listing_disabled`.
struct Disabled {
    inner: Arc<dyn DaemonLink>,
}

impl DaemonLink for Disabled {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.inner.request(request, stream)
    }

    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        self.inner.request_now(request, stream)
    }

    fn request_with(
        &self,
        ctx: RequestContext,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let code = match request {
            Request::Peer(PeerRequest::ListRooms {}) => "peer_cap",
            Request::Peer(PeerRequest::GetRoom { .. }) => "listing_disabled",
            _ => return self.inner.request_with(ctx, request, stream),
        };
        Box::pin(async move { Err(code.to_owned()) })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answer_about_another_room_is_a_bad_reply() {
    let row = json!({
        "roomId": "s2", "roomName": "n", "harnessId": "h2", "name": "main",
        "kind": "claude", "phase": "idle",
    });
    let replies = [
        json!({ "roomId": "s2", "name": "n", "harnesses": [] }),
        json!({ "roomId": "s1", "name": "n", "harnesses": [row] }),
    ];
    for lie in replies {
        let mut pair = Pair::linked(None).await;
        lying(&mut pair, lie).await;
        let state = agent(&pair.a, DEADLINE);
        let room = format!("{}/s1", pair.b.id);
        starts(get(&state, &room).await, "bad_reply");
    }
    let mut pair = Pair::linked(None).await;
    lying(&mut pair, json!({ "harnesses": [row], "hasMore": false })).await;
    let state = agent(&pair.a, DEADLINE);
    let room = format!("{}/s1", pair.b.id);
    starts(harnesses(&state, Some(&room)).await, "bad_reply");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_routes_reach_a_linked_daemon() {
    let pair = Pair::linked(None).await;
    let b = pair.b.id.clone();
    save(&pair.b.daemon.db, &[at("s1", FOLDER)]);
    let token = pair.a.db.ensure_room_token("s1", 1).unwrap();
    crate::tls::install_rustls_provider();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let state = Arc::new(agent(&pair.a, DEADLINE));
    tokio::spawn(crate::agent_api::http::serve(listener, state));
    let http = reqwest::Client::new();
    let fetch = async |path: String| -> Value {
        let sent = http.get(format!("{base}{path}")).bearer_auth(&token).send();
        let answer = sent.await.unwrap();
        assert_eq!(answer.status(), 200, "{path}");
        answer.json().await.unwrap()
    };

    let room = fetch(format!("/api/rooms/{b}%2Fs1")).await;
    assert_eq!(room["room_id"], format!("{b}/s1"));
    let one = fetch(format!("/api/harnesses?room={b}%2Fs1")).await;
    assert_eq!(one["harnesses"][0]["harness_id"], format!("{b}/h1"));
    let found = fetch(format!("/api/rooms/find?path={FOLDER}&daemon={b}")).await;
    assert_eq!(found["rooms"][0]["room_id"], format!("{b}/s1"));

    for wrong in ["daemonId", "daemon_id"] {
        let url = format!("{base}/api/rooms/find?path={FOLDER}&{wrong}={b}");
        let answer = http.get(url).bearer_auth(&token).send().await.unwrap();
        assert_eq!(answer.status(), 400, "{wrong}");
        let body: Value = answer.json().await.unwrap();
        assert!(body["error"].as_str().unwrap().contains(wrong), "{body}");
    }
}
