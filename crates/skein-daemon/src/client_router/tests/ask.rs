//! How the legs of one agent request combine.

use std::time::Duration;

use futures_util::FutureExt;
use serde_json::{Value, json};
use skein_proto::request::Reply;
use skein_proto::wire::{Capability, ClientKind};

use super::support::{FakeLocal, peer, router};
use crate::client_router::{Leg, all_answers, first_success};

const LONG: Duration = Duration::from_secs(60);
const D: [Capability; 1] = [Capability::Design];
const F: [Capability; 1] = [Capability::FilesDirty];

#[allow(clippy::unnecessary_wraps)] // the shape `answer` takes
fn ok(v: Value) -> Result<Reply, String> {
    Ok(Reply::Json(v))
}

fn ready(label: &str, outcome: Result<Value, String>) -> Leg<'static> {
    Leg {
        label: label.to_owned(),
        responder: crate::client_router::Responder::Local,
        fut: async move { outcome }.boxed(),
    }
}

#[tokio::test(start_paused = true)]
async fn first_success_wins_over_a_failing_peer() {
    let r = router(&FakeLocal::new(false));
    let (a, ha) = peer(&r, ClientKind::App, &D);
    let (b, hb) = peer(&r, ClientKind::App, &D);
    let legs = r.peer_legs(Capability::Design, "design.state", &json!({}), LONG);
    let got = tokio::join!(
        first_success(legs),
        a.answer(&ha, 0, Err("no such pane".to_owned())),
        b.answer(&hb, 0, ok(json!("b"))),
    )
    .0;
    assert_eq!(got.unwrap(), json!("b"));
}

#[tokio::test(start_paused = true)]
async fn when_all_fail_the_refusal_is_the_error() {
    let r = router(&FakeLocal::new(false));
    let (a, ha) = peer(&r, ClientKind::App, &D);
    let (_b, hb) = peer(&r, ClientKind::App, &D);
    let legs = r.peer_legs(Capability::Design, "design.state", &json!({}), LONG);
    let (got, ()) = tokio::join!(first_success(legs), async {
        // b disconnects, a refuses: the refusal is what the caller can act on.
        drop(hb);
        a.answer(&ha, 0, Err("no such pane".to_owned())).await;
    });
    let err = got.unwrap_err();
    assert!(err.contains("no such pane"), "{err}");
    assert!(err.contains("app client 1"), "{err}");
}

#[tokio::test(start_paused = true)]
async fn when_all_are_unreachable_every_failure_is_kept_for_the_error_mapping() {
    let r = router(&FakeLocal::new(false));
    let (_a, _ha) = peer(&r, ClientKind::App, &D);
    let (_b, hb) = peer(&r, ClientKind::App, &D);
    let legs = r.peer_legs(Capability::Design, "design.state", &json!({}), LONG);
    let (got, ()) = tokio::join!(first_success(legs), async {
        drop(hb);
    });
    let err = got.unwrap_err();
    assert!(err.contains("timed out after"), "{err}");
    assert!(err.contains("client disconnected"), "{err}");
    assert!(crate::client_router::is_unavailable(&err));
}

#[test]
fn client_side_cannot_answer_messages_are_unavailable() {
    for message in [
        skein_proto::wire::CLIENT_NO_WINDOW,
        skein_proto::wire::CLIENT_NOT_ANSWERING,
        skein_proto::wire::CLIENT_DROPPED_CALL,
    ] {
        assert!(crate::client_router::is_unavailable(message), "{message}");
    }
}

#[tokio::test]
async fn one_cannot_answer_failure_and_one_timeout_report_as_unavailable() {
    for cannot in [
        skein_proto::wire::CLIENT_NO_WINDOW,
        skein_proto::wire::CLIENT_NOT_ANSWERING,
        skein_proto::wire::CLIENT_DROPPED_CALL,
    ] {
        let got = first_success(vec![
            ready("app client 1", Err(cannot.to_owned())),
            ready("app client 2", Err("timed out after 5s".to_owned())),
        ])
        .await;
        let err = got.unwrap_err();
        assert!(crate::client_router::is_unavailable(&err), "{err}");
        assert!(
            err.contains(cannot) && err.contains("timed out after"),
            "{err}"
        );
    }
}

#[tokio::test]
async fn a_single_failing_leg_keeps_its_own_message() {
    let got = first_success(vec![ready("the app", Err("bad branch".to_owned()))]).await;
    assert_eq!(got.unwrap_err(), "bad branch");
    let got = all_answers(vec![ready("the app", Err("bad branch".to_owned()))]).await;
    assert_eq!(got.unwrap_err(), "bad branch");
}

#[tokio::test(start_paused = true)]
async fn all_answers_collects_every_peer_in_connection_order() {
    let r = router(&FakeLocal::new(false));
    let (a, ha) = peer(&r, ClientKind::App, &F);
    let (b, hb) = peer(&r, ClientKind::Cli, &F);
    let legs = r.peer_legs(Capability::FilesDirty, "files.dirty", &json!({}), LONG);
    let got = tokio::join!(
        all_answers(legs),
        // b answers first; the order of the result is still a, b.
        b.answer(&hb, 0, ok(json!({ "dirty": [] }))),
        a.answer(
            &ha,
            0,
            ok(json!({ "dirty": [{ "harnessId": "h", "names": ["x"] }] }))
        ),
    )
    .0;
    let got = got.unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[0]["dirty"][0]["names"][0], "x");
    assert_eq!(got[1], json!({ "dirty": [] }));
}

#[tokio::test(start_paused = true)]
async fn all_answers_fails_naming_the_client_that_failed() {
    let r = router(&FakeLocal::new(false));
    let (a, ha) = peer(&r, ClientKind::App, &F);
    let (b, hb) = peer(&r, ClientKind::App, &F);
    let legs = r.peer_legs(Capability::FilesDirty, "files.dirty", &json!({}), LONG);
    let got = tokio::join!(
        all_answers(legs),
        a.answer(&ha, 0, ok(json!({ "dirty": [] }))),
        b.answer(&hb, 0, Err("store locked".to_owned())),
    )
    .0;
    let err = got.unwrap_err();
    assert!(
        err.contains("app client 2") && err.contains("store locked"),
        "{err}"
    );
}

#[tokio::test(start_paused = true)]
async fn all_answers_fails_promptly_when_a_peer_disconnects_mid_call() {
    let r = router(&FakeLocal::new(false));
    let (a, ha) = peer(&r, ClientKind::App, &F);
    let (b, hb) = peer(&r, ClientKind::App, &F);
    let legs = r.peer_legs(Capability::FilesDirty, "files.dirty", &json!({}), LONG);
    let start = tokio::time::Instant::now();
    let (got, (), ()) = tokio::join!(
        all_answers(legs),
        a.answer(&ha, 0, ok(json!({ "dirty": [] }))),
        async {
            while b.calls() == 0 {
                tokio::task::yield_now().await;
            }
            drop(hb);
        },
    );
    let err = got.unwrap_err();
    assert!(err.contains("client disconnected"), "{err}");
    assert!(
        start.elapsed() < Duration::from_secs(1),
        "waited for the timeout"
    );
    assert_eq!(r.peers_with(Capability::FilesDirty).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn all_answers_fails_when_a_peer_never_answers() {
    let r = router(&FakeLocal::new(false));
    let (_a, _ha) = peer(&r, ClientKind::App, &F);
    let legs = r.peer_legs(
        Capability::FilesDirty,
        "files.dirty",
        &json!({}),
        Duration::from_secs(5),
    );
    let err = all_answers(legs).await.unwrap_err();
    assert!(err.contains("timed out after"), "{err}");
}
