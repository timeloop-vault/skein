//! `request_frontend` and `request_frontend_all` over a router with a local
//! client and socket peers (#797).

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use skein_proto::request::Reply;
use skein_proto::wire::{Capability, ClientKind};

use super::state::AgentApiState;
use super::tests::{agent_api_state, fixture};
use crate::client_router::tests::support::{FakeLocal, peer, router};

const T: Duration = Duration::from_secs(30);

fn state_over(
    f: &super::tests::Fixture,
    local: &Arc<FakeLocal>,
) -> (AgentApiState, Arc<crate::client_router::ClientRouter>) {
    let mut state = agent_api_state(f);
    let r = router(local);
    state.clients = Some(Arc::clone(&r));
    (state, r)
}

#[tokio::test(start_paused = true)]
async fn the_first_answer_wins_and_the_unanswered_local_request_is_cleaned_up() {
    let f = fixture();
    let local = FakeLocal::new(true);
    let (state, r) = state_over(&f, &local);
    let (p, h) = peer(&r, ClientKind::App, &[Capability::Design]);
    let (tray, _t) = peer(&r, ClientKind::Tray, &[]);

    let (got, ()) = tokio::join!(
        state.request_frontend("design.state", json!({ "a": 1 }), T),
        p.answer(&h, 0, Ok(Reply::Json(json!({ "from": "peer" })))),
    );
    assert_eq!(got.unwrap(), json!({ "from": "peer" }));
    assert_eq!(
        local.requests.lock().len(),
        1,
        "the local client was asked too"
    );
    assert!(state.pending_requests.lock().is_empty());
    assert_eq!(tray.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn the_local_answer_counts_when_a_peer_is_silent() {
    let f = fixture();
    let local = FakeLocal::new(true);
    let (state, r) = state_over(&f, &local);
    let (_p, _h) = peer(&r, ClientKind::App, &[Capability::Design]);
    let (got, ()) = tokio::join!(
        state.request_frontend("design.state", json!({}), T),
        async {
            while local.requests.lock().is_empty() {
                tokio::task::yield_now().await;
            }
            let id = local.requests.lock()[0].id.clone();
            state.complete_request(&id, Ok(json!("local"))).unwrap();
        },
    );
    assert_eq!(got.unwrap(), json!("local"));
}

#[tokio::test(start_paused = true)]
async fn all_must_answer_and_a_silent_local_client_times_out() {
    let f = fixture();
    let local = FakeLocal::new(true);
    let (state, r) = state_over(&f, &local);
    let (p, h) = peer(&r, ClientKind::App, &[Capability::FilesDirty]);
    let (got, ()) = tokio::join!(
        state.request_frontend_all("files.dirty", json!({}), Duration::from_secs(5)),
        p.answer(&h, 0, Ok(Reply::Json(json!({ "dirty": [] })))),
    );
    let err = got.unwrap_err();
    assert!(err.contains("timed out after"), "{err}");
    assert!(state.pending_requests.lock().is_empty());
}

#[tokio::test(start_paused = true)]
async fn all_answers_arrive_local_first() {
    let f = fixture();
    let local = FakeLocal::new(true);
    let (state, r) = state_over(&f, &local);
    let (p, h) = peer(&r, ClientKind::App, &[Capability::FilesDirty]);
    let (got, (), ()) = tokio::join!(
        state.request_frontend_all("files.dirty", json!({}), T),
        p.answer(&h, 0, Ok(Reply::Json(json!({ "dirty": ["peer"] })))),
        async {
            while local.requests.lock().is_empty() {
                tokio::task::yield_now().await;
            }
            let id = local.requests.lock()[0].id.clone();
            state
                .complete_request(&id, Ok(json!({ "dirty": ["local"] })))
                .unwrap();
        },
    );
    assert_eq!(
        got.unwrap(),
        vec![json!({ "dirty": ["local"] }), json!({ "dirty": ["peer"] })]
    );
}

#[tokio::test]
async fn no_capable_client_and_unknown_kinds_are_errors() {
    let f = fixture();
    let local = FakeLocal::new(false);
    let (state, r) = state_over(&f, &local);
    let (_t, _h) = peer(&r, ClientKind::Tray, &[]);
    let err = state
        .request_frontend("design.state", json!({}), T)
        .await
        .unwrap_err();
    assert!(err.contains("no webview is listening"), "{err}");
    let err = state
        .request_frontend_all("files.dirty", json!({}), T)
        .await
        .unwrap_err();
    assert!(err.contains("no webview is listening"), "{err}");
    let err = state
        .request_frontend("pick-folder", json!({}), T)
        .await
        .unwrap_err();
    assert!(err.contains("unknown agent request kind"), "{err}");
    assert!(!state.has_client_for(Capability::Design));
    assert!(!state.has_view_client());
}
