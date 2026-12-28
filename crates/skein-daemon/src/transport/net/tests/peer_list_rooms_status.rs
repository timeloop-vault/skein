//! `last_status` of a linked daemon's rooms in `list_rooms` (#1161): read
//! from the asking daemon's own mailbox, matched on daemon and room id.

use serde_json::{Value, json};

use super::peer_list_rooms::{DEADLINE, agent, daemon, list, refetched};
use super::peer_mail_support::{Pair, Way};
use super::support_http::eventually;
use crate::daemon::Daemon;
use crate::db::HarnessMessageRow;

/// Stores, on `on`, mail from room `s2` of `from` (`None`: `on` itself) to
/// room `to`.
fn mail(on: &Daemon, from: Option<&str>, to: &str, body: &str, created_ms: i64) {
    on.db
        .insert_harness_message(&HarnessMessageRow {
            id: format!("{body}-{created_ms}"),
            room_id: to.to_owned(),
            harness_id: format!("h{}", &to[1..]),
            from_room_id: "s2".to_owned(),
            from_harness_id: Some("h2".to_owned()),
            body: body.to_owned(),
            created_ms,
            from_daemon_id: from.map(str::to_owned),
            sent_ms: from.map(|_| created_ms + 1000),
            ..Default::default()
        })
        .unwrap();
}

fn row<'a>(out: &'a Value, id: &str) -> &'a Value {
    let rows = out["rooms"].as_array().unwrap();
    rows.iter().find(|r| r["room_id"] == id).unwrap()
}

fn status(first_line: &str, created_ms: i64) -> Value {
    json!({ "first_line": first_line, "created_ms": created_ms })
}

/// A linked pair whose `a` holds a cache of `b`'s rooms.
async fn cached_pair() -> Pair {
    let pair = Pair::linked(None).await;
    refetched(&pair.a, &pair.b.id, 2).await;
    pair
}

/// The listing while the link is up, then from the cache with it down.
async fn live_then_stale(pair: &Pair, args: Value) -> [Value; 2] {
    let state = agent(&pair.a, DEADLINE);
    let b = pair.b.id.clone();
    let up = list(&state, args.clone()).await;
    assert_eq!(daemon(&up, &b)["state"], "live");
    assert_eq!(row(&up, &format!("{b}/s2")).get("stale"), None);
    pair.pause().await;
    let down = list(&state, args).await;
    assert_eq!(daemon(&down, &b)["state"], "stale");
    assert_eq!(row(&down, &format!("{b}/s2"))["stale"], true);
    [up, down]
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_rooms_mail_is_its_last_status_live_and_stale() {
    for args in [json!({}), json!({ "fields": "summary" })] {
        let pair = cached_pair().await;
        let b = pair.b.id.clone();
        mail(&pair.a, Some(&b), "s1", "\n status: done \nthe details", 42);
        for out in live_then_stale(&pair, args.clone()).await {
            let peer = row(&out, &format!("{b}/s2"));
            assert_eq!(peer["last_status"], status("status: done", 42), "{args}");
            let other = row(&out, &format!("{b}/s1"));
            assert_eq!(other.get("last_status"), None, "{out}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn equal_room_ids_keep_their_own_last_status() {
    for (from_peer, from_local) in [(true, false), (false, true), (true, true)] {
        let pair = cached_pair().await;
        let b = pair.b.id.clone();
        if from_peer {
            mail(&pair.a, Some(&b), "s1", "from the peer", 10);
        }
        if from_local {
            mail(&pair.a, None, "s1", "from here", 20);
        }
        let peer = from_peer.then(|| status("from the peer", 10));
        let local = from_local.then(|| status("from here", 20));
        for out in live_then_stale(&pair, json!({})).await {
            let got = row(&out, &format!("{b}/s2")).get("last_status");
            assert_eq!(got, peer.as_ref(), "{out}");
            assert_eq!(row(&out, "s2").get("last_status"), local.as_ref(), "{out}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_peer_rooms_mail_to_another_room_is_not_shown() {
    let pair = cached_pair().await;
    let b = pair.b.id.clone();
    mail(&pair.a, Some(&b), "s2", "for s2 only", 10);
    for out in live_then_stale(&pair, json!({})).await {
        for id in [format!("{b}/s2"), "s2".to_owned()] {
            assert_eq!(row(&out, &id).get("last_status"), None, "{out}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_sent_over_the_link_is_the_senders_last_status() {
    let pair = cached_pair().await;
    let b = pair.b.id.clone();
    // B's `s1` to A's `s1`, which is also the room that lists.
    pair.send(Way::BToA, "status: over the link").await;
    eventually("the delivery", || pair.inbox(Way::BToA).len() == 1).await;
    let stored = pair.inbox(Way::BToA)[0].created_ms;
    for out in live_then_stale(&pair, json!({})).await {
        let peer = row(&out, &format!("{b}/s1"));
        let expected = status("status: over the link", stored);
        assert_eq!(peer["last_status"], expected, "{out}");
        assert_eq!(row(&out, "s1").get("last_status"), None, "{out}");
    }
}
