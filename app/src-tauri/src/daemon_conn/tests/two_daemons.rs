//! Two daemons connected at once (#985): a local one and a remote one, both
//! real socket servers, both behind one `DaemonSet`.

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_daemon::event_sink::EventSink;
use skein_proto::Reply;

use super::fixture::{Hooks, Rig};
use crate::daemon_conn::{CallServer, DaemonSet, DaemonState};
use crate::socket_test_support::{read_request, wait_until};

const A: &str = "daemon-a";
const B: &str = "daemon-b";

/// What the app forwards to the webview, as the shared events seam sees it.
#[derive(Default)]
struct RecordingEvents(Mutex<Vec<(String, Value)>>);

impl EventSink for RecordingEvents {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        let value = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        self.0.lock().push((event.to_owned(), value));
        Ok(())
    }
}

/// Answers every daemon-to-client call with the id of the daemon whose
/// connection delivered it, so a test sees which receiver got which call.
fn answering_by_daemon() -> CallServer {
    Arc::new(|daemon, mut receiver| {
        tokio::spawn(async move {
            while let Some(incoming) = receiver.recv().await {
                incoming.reply(Ok(Reply::Json(json!({ "answeredFor": daemon }))));
            }
        });
    })
}

struct Pair {
    a: Rig,
    b: Rig,
    set: DaemonSet,
    events: Arc<RecordingEvents>,
}

/// A local daemon `A` and a remote daemon `B`, both connected, sharing one
/// recording events seam and one call-answering seam.
async fn connected_pair(serving: bool) -> Pair {
    let events = Arc::new(RecordingEvents::default());
    let hooks = || Hooks {
        events: Arc::clone(&events) as Arc<dyn EventSink>,
        serve_calls: Some(answering_by_daemon()),
    };
    let a = Rig::local_with(hooks());
    let b = if serving {
        // A local-kind stand-in for a second daemon that IS served calls (a
        // real remote never is), so the routing of replies can be seen.
        Rig::local_with(hooks())
    } else {
        Rig::remote_with(B, hooks())
    };
    a.bring_daemon_up_named(A);
    b.bring_daemon_up_named(B);
    let set = DaemonSet::new(a.sup.clone());
    set.add_remote(B.to_owned(), b.sup.clone());
    assert!(matches!(
        a.sup.connect_or_start().await,
        DaemonState::Connected { .. }
    ));
    assert!(matches!(
        b.sup.connect_or_start().await,
        DaemonState::Connected { .. }
    ));
    Pair { a, b, set, events }
}

async fn answer_of(set: &DaemonSet, daemon: Option<&str>) -> Reply {
    set.link(daemon)
        .unwrap()
        .request(read_request(), None)
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_route_by_daemon() {
    let p = connected_pair(false).await;

    assert_eq!(answer_of(&p.set, None).await, Reply::Json(json!(A)));
    assert_eq!(answer_of(&p.set, Some(A)).await, Reply::Json(json!(A)));
    assert_eq!(answer_of(&p.set, Some(B)).await, Reply::Json(json!(B)));
    assert!(p.set.link(Some("nobody")).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn events_carry_their_daemon() {
    let p = connected_pair(false).await;

    p.a.daemon_emit("skein://ping", &json!({ "from": "a" }));
    p.b.daemon_emit("skein://ping", &json!({ "from": "b" }));
    wait_until("both events", || p.events.0.lock().len() >= 2).await;

    let seen = p.events.0.lock().clone();
    for (name, payload) in &seen {
        assert_eq!(name, "skein://ping");
        let expected = if payload["from"] == "a" { A } else { B };
        assert_eq!(payload["daemon"], json!(expected), "{payload}");
    }
    let froms: Vec<_> = seen.iter().map(|(_, p)| p["from"].clone()).collect();
    assert!(froms.contains(&json!("a")) && froms.contains(&json!("b")));
}

#[tokio::test(flavor = "multi_thread")]
async fn client_call_replies_go_to_the_daemon_that_asked() {
    let p = connected_pair(true).await;

    // Each daemon asks its client at the same moment; the answer names the
    // connection that delivered the call, so a swapped reply would show.
    let from_a = p.a.daemon_ask("files.dirty", &json!({ "roomId": "r" }));
    let from_b = p.b.daemon_ask("files.dirty", &json!({ "roomId": "r" }));

    assert_eq!(
        from_a.await.unwrap().unwrap(),
        json!({ "answeredFor": A }),
        "A got B's reply"
    );
    assert_eq!(
        from_b.await.unwrap().unwrap(),
        json!({ "answeredFor": B }),
        "B got A's reply"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_build_rule_differs_by_kind_in_one_set() {
    let a = Rig::local_with(Hooks::default());
    let b = Rig::remote_with(B, Hooks::default());
    a.bring_daemon_up_named_as("some-other-build", A);
    b.bring_daemon_up_named_as("some-other-build", B);
    let set = DaemonSet::new(a.sup.clone());
    set.add_remote(B.to_owned(), b.sup.clone());

    let local = a.sup.connect_or_start().await;
    let remote = b.sup.connect_or_start().await;

    assert!(
        !matches!(local, DaemonState::Connected { .. }),
        "the local daemon must match the app's build exactly: {local:?}"
    );
    assert!(
        a.sup.link().get().is_none(),
        "no link to a mismatched local daemon"
    );
    assert!(
        matches!(remote, DaemonState::Connected { .. }),
        "{remote:?}"
    );
    assert_eq!(answer_of(&set, Some(B)).await, Reply::Json(json!(B)));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_daemon_dropping_leaves_the_other_connected() {
    let p = connected_pair(false).await;

    p.b.kill_daemon();
    p.b.wait_state("B to leave connected", |s| {
        !matches!(s, DaemonState::Connected { .. })
    })
    .await;

    assert!(matches!(p.a.sup.state(), DaemonState::Connected { .. }));
    assert_eq!(answer_of(&p.set, Some(A)).await, Reply::Json(json!(A)));

    // B comes back and is reconnected without touching A.
    p.b.bring_daemon_up_named(B);
    p.b.wait_state("B to reconnect", |s| {
        matches!(s, DaemonState::Connected { .. })
    })
    .await;
    assert_eq!(answer_of(&p.set, Some(B)).await, Reply::Json(json!(B)));
    assert!(matches!(p.a.sup.state(), DaemonState::Connected { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn state_events_name_their_daemon() {
    let p = connected_pair(false).await;

    let a_events = p.a.state_events.lock().clone();
    let b_events = p.b.state_events.lock().clone();
    assert!(!a_events.is_empty() && !b_events.is_empty());
    assert!(a_events.iter().all(|e| e.is_local));
    assert!(b_events.iter().all(|e| !e.is_local));
    let last_a = a_events.last().unwrap();
    assert_eq!(last_a.daemon_id.as_deref(), Some(A));
    assert!(matches!(last_a.state, DaemonState::Connected { .. }));
    let last_b = b_events.last().unwrap();
    assert_eq!(last_b.daemon_id.as_deref(), Some(B));
    assert!(matches!(last_b.state, DaemonState::Connected { .. }));
}
