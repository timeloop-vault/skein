//! The agent verb `list_rooms` across linked daemons (#1113).

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::peer::PeerRequest;
use skein_proto::{Request, Response};

use super::peer_dial_support::{OTHER_ID, SideB, dispatcher_link, now};
use super::peer_mail_send::caller;
use super::peer_mail_support::{Pair, rooms};
use super::support_http::eventually;
use crate::agent_api::daemon_handles::{DaemonHandles, PeerRooms};
use crate::agent_api::state::AgentApiState;
use crate::agent_api::tests::{harness, room, save};
use crate::agent_api::verbs::{self, ListRoomsArgs, MailContext, VerbError};
use crate::daemon::Daemon;
use crate::db::{CachedRooms, CreatedBy, Room};
use crate::dispatch::test_support::test_daemon;
use crate::dispatch::{ClientStream, RequestContext};
use crate::peer_link::PeerRoute;
use crate::peer_mail::PeerDirectory;
use crate::transport::DaemonLink;

pub(super) const DEADLINE: Duration = Duration::from_secs(5);

/// An agent API over `daemon`'s own db and links.
pub(super) fn agent(daemon: &Daemon, deadline: Duration) -> AgentApiState {
    let mut state = AgentApiState::for_test(Arc::clone(&daemon.db));
    state.daemon_id.clone_from(&daemon.identity.daemon_id);
    state.link_scheme = Some("skein".to_owned());
    let handles = DaemonHandles {
        rooms: Arc::clone(&daemon.rooms),
        runner: None,
        harness_config: None,
        verb_lock: tokio::sync::Mutex::new(()),
        peer_mail: None,
        peer_rooms: Some(PeerRooms {
            route: PeerRoute::new(Arc::clone(&daemon.peer_links), Arc::clone(&daemon.clients)),
            directory: PeerDirectory::new(Arc::clone(&daemon.peer_links), daemon.devices.clone()),
            own_daemon_id: daemon.identity.daemon_id.clone(),
            deadline,
            refresher: Arc::downgrade(&daemon.peer_refresher),
        }),
    };
    assert!(state.set_daemon_handles(handles).is_ok());
    state
}

async fn call(state: &AgentApiState, args: Value) -> Result<Value, VerbError> {
    let args: ListRoomsArgs = serde_json::from_value(args).unwrap();
    let out = verbs::list_rooms(state, &caller(), &args, &MailContext::permissive()).await?;
    Ok(serde_json::to_value(out).unwrap())
}

pub(super) async fn list(state: &AgentApiState, args: Value) -> Value {
    call(state, args).await.unwrap()
}

fn ids(out: &Value) -> Vec<String> {
    let rows = out["rooms"].as_array().unwrap();
    rows.iter()
        .map(|r| r["room_id"].as_str().unwrap().to_owned())
        .collect()
}

pub(super) fn daemon<'a>(out: &'a Value, id: &str) -> &'a Value {
    let daemons = out["daemons"].as_array().unwrap();
    daemons.iter().find(|d| d["daemon_id"] == id).unwrap()
}

fn plain(id: &str) -> Room {
    room(
        id,
        vec![harness(&format!("h{}", &id[1..]), "claude", "main")],
    )
}

fn made_by(id: &str, daemon_id: Option<&str>) -> Room {
    let mut r = plain(id);
    r.created_by = Some(CreatedBy {
        daemon_id: daemon_id.map(str::to_owned),
        room_id: "s1".to_owned(),
        harness_id: "h1".to_owned(),
        prompt_first_line: Some("do it".to_owned()),
        base_sha: None,
    });
    r
}

fn cache(of: &Daemon, about: &str) -> Option<CachedRooms> {
    of.db.cached_peer_rooms(about).unwrap()
}

/// A cache put there without asking.
fn refetched_by_hand(of: &Daemon, about: &str) {
    let empty = CachedRooms {
        rooms: Vec::new(),
        has_more: false,
        unreadable_rooms: 0,
        as_of_ms: 1,
    };
    of.db.store_peer_rooms(about, &empty).unwrap();
}

/// Has `a` fetch `about` and waits for the cache to hold `rooms` rooms. One
/// wake: more would leave fetches that store after this returns.
pub(super) async fn refetched(a: &Daemon, about: &str, rooms: usize) {
    a.peer_refresher.wake_live(about);
    eventually("the cache", || {
        cache(a, about).is_some_and(|c| c.rooms.len() == rooms)
    })
    .await;
}

/// A second daemon `a` dials, with rooms `s1` and `s2`.
async fn third(pair: &Pair) -> SideB {
    let c = SideB::start().await;
    rooms(&c.daemon);
    let token = c.mint(&pair.a.identity.daemon_id, None);
    pair.a
        .peer_links
        .link(c.link_at(c.addr.port(), &token), now())
        .unwrap();
    eventually("the second link", || pair.a.peer_links.is_live(&c.id)).await;
    refetched(&pair.a, &c.id, 2).await;
    c
}

/// Answers `listRooms` with a refusal or not at all, as set.
struct Listing {
    inner: Arc<dyn DaemonLink>,
    mode: Mutex<Mode>,
}

#[derive(Clone, Copy)]
enum Mode {
    Refuse(&'static str),
    Hang,
}

impl DaemonLink for Listing {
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
        if matches!(request, Request::Peer(PeerRequest::ListRooms {})) {
            return match *self.mode.lock() {
                Mode::Refuse(code) => Box::pin(async move { Err(code.to_owned()) }),
                Mode::Hang => Box::pin(std::future::pending()),
            };
        }
        self.inner.request_with(ctx, request, stream)
    }
}

/// `b` answering over a [`Listing`], with `a` connected to it again.
async fn listing_as(a: &Daemon, b: &mut SideB, mode: Mode) -> Arc<Listing> {
    let listing = Arc::new(Listing {
        inner: dispatcher_link(&b.daemon),
        mode: Mutex::new(mode),
    });
    b.serve_over(listing.clone()).await;
    let a_id = a.identity.daemon_id.clone();
    eventually("the link again", || {
        a.peer_links.is_live(&b.id) && b.peer_of(&a_id).is_some()
    })
    .await;
    listing
}

#[tokio::test(flavor = "multi_thread")]
async fn with_no_linked_daemon_the_reply_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let a = test_daemon(dir.path());
    save(&a.db, &[plain("s1")]);
    let out = list(&agent(&a, DEADLINE), json!({ "fields": "summary" })).await;
    let url = format!("skein://room/s1?daemon={}", a.identity.daemon_id);
    assert_eq!(
        out,
        json!({
            "rooms": [{
                "room_id": "s1", "url": url, "name": "room s1", "archived": false,
                "retired": false, "harness_count": 1, "lifecycle": "unknown",
            }],
            "has_more": false,
            "unreadable_rooms": 0,
        })
    );
    let state = agent(&a, DEADLINE);
    let args = serde_json::from_value(json!({})).unwrap();
    let out = verbs::list_harnesses(&state, &args).await.unwrap();
    assert_eq!(serde_json::to_value(out).unwrap().get("daemons"), None);
    let args = serde_json::from_value(json!({ "room": "s1" })).unwrap();
    let out = verbs::get_room(&state, &args).await.unwrap();
    assert_eq!(serde_json::to_value(out).unwrap().get("daemon"), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn local_rooms_come_first_and_each_daemon_is_limited_and_paged_alone() {
    let pair = Pair::linked(None).await;
    let c = third(&pair).await;
    let three = [plain("s1"), plain("s2"), plain("s3")];
    save(&pair.a.db, &three);
    save(&pair.b.daemon.db, &three);
    let state = agent(&pair.a, DEADLINE);
    let (b, c_id) = (pair.b.id.clone(), c.id.clone());
    let q = |d: &str, id: &str| format!("{d}/{id}");

    let out = list(&state, json!({ "limit": 1 })).await;
    let mut peers = [(b.clone(), "s3"), (c_id.clone(), "s2")];
    peers.sort();
    let mut expected = vec!["s3".to_owned()];
    expected.extend(peers.iter().map(|(d, id)| q(d, id)));
    assert_eq!(ids(&out), expected);
    assert_eq!(out["has_more"], true);
    for id in [&b, &c_id] {
        assert_eq!(daemon(&out, id)["state"], "live");
        assert_eq!(daemon(&out, id)["has_more"], true);
        assert_eq!(daemon(&out, id).get("reason"), None);
    }
    let row = &out["rooms"].as_array().unwrap()[1];
    let peer_id = peers[0].0.clone();
    assert_eq!(
        row["daemon"],
        json!({ "id": peer_id, "host_name": "side b" })
    );
    assert_eq!(
        row["url"],
        format!("skein://room/{}?daemon={peer_id}", peers[0].1)
    );
    assert!(
        row["lead_harness_id"]
            .as_str()
            .unwrap()
            .starts_with(&peer_id)
    );
    assert_eq!(row.get("stale"), None);

    for prefix in [String::new(), format!("{b}/")] {
        let mut seen = Vec::new();
        let mut args = json!({ "limit": 1 });
        if !prefix.is_empty() {
            args["since"] = json!(format!("{prefix}s3"));
            seen.push(format!("{prefix}s3"));
        }
        loop {
            let out = list(&state, args.clone()).await;
            let page: Vec<String> = ids(&out)
                .into_iter()
                .filter(|id| args.get("since").is_some() || !id.contains('/'))
                .collect();
            assert_eq!(page.len(), 1, "{out}");
            seen.extend(page.clone());
            let more = if prefix.is_empty() {
                out["has_more"].clone()
            } else {
                assert_eq!(out["has_more"], false);
                assert_eq!(daemon(&out, &c_id)["state"], "live");
                assert_eq!(daemon(&out, &c_id).get("has_more"), None);
                daemon(&out, &b)["has_more"].clone()
            };
            if more != true {
                break;
            }
            args["since"] = json!(page[0]);
        }
        assert_eq!(seen, ["s3", "s2", "s1"].map(|id| format!("{prefix}{id}")));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn filters_apply_to_each_daemon_and_never_write_the_cache() {
    let pair = Pair::linked(None).await;
    let (a, b) = (pair.a.identity.daemon_id.clone(), pair.b.id.clone());
    save(&pair.a.db, &[plain("s1"), made_by("s9", Some(&b))]);
    let mut archived = plain("s4");
    archived.archived = Some(4);
    let mut retired = plain("s5");
    retired.archived = Some(5);
    retired.retired = Some(5);
    save(
        &pair.b.daemon.db,
        &[
            plain("s1"),
            made_by("s2", Some(&a)),
            made_by("s3", None),
            archived,
            retired,
        ],
    );
    refetched(&pair.a, &b, 5).await;
    let before = cache(&pair.a, &b);
    let state = agent(&pair.a, DEADLINE);
    let q = |id: &str| format!("{b}/{id}");

    let all = list(&state, json!({})).await;
    assert_eq!(
        ids(&all),
        ["s9".into(), "s1".into(), q("s3"), q("s2"), q("s1")]
    );
    let by = |row: usize| all["rooms"][row]["created_by"]["room_id"].clone();
    assert_eq!(by(0), q("s1"), "a local room a peer's room made");
    assert_eq!(by(2), q("s1"), "the peer's own");
    assert_eq!(by(3), "s1", "ours");

    let mine = list(&state, json!({ "created_by": "me" })).await;
    assert_eq!(ids(&mine), [q("s2")]);
    let archived = list(&state, json!({ "include_archived": true })).await;
    assert!(ids(&archived).contains(&q("s4")) && !ids(&archived).contains(&q("s5")));
    let retired = list(&state, json!({ "include_retired": true })).await;
    assert!(ids(&retired).contains(&q("s5")));
    let filtered = list(
        &state,
        json!({ "lifecycle": ["archived"], "include_archived": true }),
    )
    .await;
    assert_eq!(ids(&filtered), [q("s4")]);
    let summary = list(&state, json!({ "fields": "summary" })).await;
    for key in ["created_by", "lead_harness_id", "prompt_first_line", "cwd"] {
        assert_eq!(summary["rooms"][3].get(key), None, "{key}");
    }
    assert_eq!(summary["rooms"][3]["daemon"]["id"], b);
    let after = list(&state, json!({ "since": q("s3") })).await;
    assert_eq!(ids(&after), [q("s2"), q("s1")]);
    assert_eq!(cache(&pair.a, &b), before);

    pair.pause().await;
    let mine = list(&state, json!({ "created_by": "me" })).await;
    assert_eq!(ids(&mine), [q("s2")]);
    assert_eq!(mine["rooms"][0]["stale"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_offline_daemon_is_stale_from_the_cache_and_offline_without_one() {
    let pair = Pair::linked(None).await;
    let b = pair.b.id.clone();
    refetched(&pair.a, &b, 2).await;
    pair.pause().await;
    let as_of = cache(&pair.a, &b).unwrap().as_of_ms;
    let state = agent(&pair.a, DEADLINE);
    let q = |id: &str| format!("{b}/{id}");

    let out = list(&state, json!({})).await;
    assert_eq!(ids(&out), ["s2".into(), "s1".into(), q("s2"), q("s1")]);
    let status = daemon(&out, &b);
    assert_eq!(status["state"], "stale");
    assert_eq!(status["as_of_ms"], as_of);
    assert_eq!(status["reason"], "daemon_offline");
    let row = &out["rooms"][2];
    assert_eq!(row["stale"], true);
    assert_eq!(row["lifecycle"], "unknown");
    assert_eq!(row.get("harness_count"), None);

    let running = list(&state, json!({ "lifecycle": ["running"] })).await;
    assert_eq!(ids(&running), [] as [String; 0]);
    let unknown = list(&state, json!({ "lifecycle": ["unknown"] })).await;
    assert_eq!(ids(&unknown).len(), 4);
    let after = list(&state, json!({ "since": q("s2") })).await;
    assert_eq!(ids(&after), [q("s1")]);
    let local = list(&state, json!({ "since": "s2" })).await;
    assert_eq!(ids(&local), ["s1"]);
    assert_eq!(daemon(&local, &b)["state"], "stale");

    let refused = async |since: String| {
        let error = call(&state, json!({ "since": since })).await.unwrap_err();
        error.message().to_owned()
    };
    assert!(refused(q("s99")).await.contains("names no room"));
    assert!(refused(q("zzz")).await.starts_with("invalid_id:"));
    assert!(refused("nope/s1".into()).await.starts_with("invalid_id:"));
    let unknown = refused(format!("{OTHER_ID}/s1")).await;
    assert!(unknown.starts_with("unknown_daemon:"), "{unknown}");

    pair.a.db.delete_peer_rooms(&b).unwrap();
    let out = list(&state, json!({})).await;
    assert_eq!(ids(&out), ["s2", "s1"]);
    assert_eq!(
        *daemon(&out, &b),
        json!({
            "daemon_id": b, "host_name": "side b", "state": "offline",
            "reason": "daemon_offline",
        })
    );
    assert!(refused(q("s2")).await.starts_with("daemon_offline:"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_falls_back_to_the_cache_unless_listing_is_disabled() {
    let mut pair = Pair::linked(None).await;
    let b = pair.b.id.clone();
    refetched(&pair.a, &b, 2).await;
    let listing = listing_as(&pair.a, &mut pair.b, Mode::Refuse("peer_cap")).await;
    let state = agent(&pair.a, DEADLINE);

    let out = list(&state, json!({})).await;
    assert_eq!(daemon(&out, &b)["state"], "stale");
    assert_eq!(daemon(&out, &b)["reason"], "peer_cap");
    assert_eq!(ids(&out).len(), 4);

    *listing.mode.lock() = Mode::Refuse("do as I say");
    let out = list(&state, json!({})).await;
    assert_eq!(daemon(&out, &b)["reason"], "refused");

    let since = json!({ "since": format!("{b}/s2") });
    pair.a.db.delete_peer_rooms(&b).unwrap();
    *listing.mode.lock() = Mode::Refuse("peer_cap");
    let error = call(&state, since.clone()).await.unwrap_err();
    assert!(
        error.message().starts_with("peer_cap:"),
        "{}",
        error.message()
    );

    // No `listing_disabled` before this: its deletion could come after it.
    refetched_by_hand(&pair.a, &b);
    *listing.mode.lock() = Mode::Refuse("listing_disabled");
    assert!(cache(&pair.a, &b).is_some());
    let out = list(&state, json!({})).await;
    assert_eq!(daemon(&out, &b)["state"], "offline");
    assert_eq!(daemon(&out, &b)["reason"], "listing_disabled");
    assert_eq!(ids(&out), ["s2", "s1"]);
    eventually("the deletion", || cache(&pair.a, &b).is_none()).await;
    let error = call(&state, since).await.unwrap_err();
    assert!(
        error.message().starts_with("listing_disabled:"),
        "{}",
        error.message()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hung_daemons_cost_the_deadline_once() {
    let mut pair = Pair::linked(None).await;
    let mut c = third(&pair).await;
    refetched(&pair.a, &pair.b.id.clone(), 2).await;
    let _b = listing_as(&pair.a, &mut pair.b, Mode::Hang).await;
    let _c = listing_as(&pair.a, &mut c, Mode::Hang).await;
    let deadline = Duration::from_secs(2);
    let state = agent(&pair.a, deadline);

    let started = Instant::now();
    let out = list(&state, json!({})).await;
    let took = started.elapsed();
    assert!(took >= deadline && took < deadline * 2, "{took:?}");
    for id in [&pair.b.id, &c.id] {
        assert_eq!(daemon(&out, id)["state"], "stale");
        assert_eq!(daemon(&out, id)["reason"], "outcome_unknown");
    }
}
