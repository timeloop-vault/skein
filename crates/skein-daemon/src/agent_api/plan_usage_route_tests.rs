//! The status line route over real HTTP (#900): `POST /api/harness/plan-usage`.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::auth;
use super::state::AgentApiState;
use super::tests::{fixture, harness, room, save};
use crate::event_sink::EventSink;
use crate::plan_usage::PLAN_USAGE_EVENT;

struct Rec(Arc<Mutex<Vec<(String, String)>>>);

impl EventSink for Rec {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        self.0.lock().unwrap().push((event.to_owned(), payload));
        Ok(())
    }
}

/// The server's state is returned so a test can read what the route stored.
async fn serve(
    db: Arc<crate::db::Database>,
) -> (
    String,
    Arc<AgentApiState>,
    Arc<Mutex<Vec<(String, String)>>>,
) {
    crate::tls::install_rustls_provider();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let mut state = AgentApiState::for_test(db);
    state.events = Some(Arc::new(Rec(Arc::clone(&log))));
    let state = Arc::new(state);
    tokio::spawn(super::http::serve(listener, Arc::clone(&state)));
    (format!("http://127.0.0.1:{port}"), state, log)
}

fn status_line() -> Value {
    json!({
        "model": { "id": "x" },
        "rate_limits": {
            "five_hour": { "used_percentage": 42.0, "resets_at": 4_102_444_800_i64 }
        }
    })
}

fn now_ms() -> u64 {
    u64::try_from(crate::review::now_ms()).unwrap()
}

#[tokio::test]
async fn the_plan_usage_route_needs_a_token() {
    let f = fixture();
    save(&f.db, &[room("r1", vec![harness("h1", "claude", "main")])]);
    let (base, state, _) = serve(Arc::clone(&f.db)).await;

    let anon = reqwest::Client::new()
        .post(format!("{base}/api/harness/plan-usage"))
        .header(auth::HARNESS_HEADER, "h1")
        .json(&status_line())
        .send()
        .await
        .unwrap();
    assert_eq!(anon.status(), 401);
    assert!(state.plan_usage.snapshot(now_ms()).is_none());
}

#[tokio::test]
async fn a_valid_report_is_stored_attributed_and_broadcast() {
    let f = fixture();
    save(&f.db, &[room("r1", vec![harness("h1", "claude", "main")])]);
    let token = f.db.ensure_room_token("r1", 1).unwrap();
    let (base, state, log) = serve(Arc::clone(&f.db)).await;

    let ok = reqwest::Client::new()
        .post(format!("{base}/api/harness/plan-usage"))
        .bearer_auth(&token)
        .header(auth::HARNESS_HEADER, "h1")
        .json(&status_line())
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 204);

    let usage = state.plan_usage.snapshot(now_ms()).expect("stored");
    assert_eq!(usage.windows.len(), 1);
    assert_eq!(usage.windows[0].key, "five_hour");
    assert_eq!(usage.harness_id.as_deref(), Some("h1"));

    let got = log.lock().unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].0, PLAN_USAGE_EVENT);
    let payload: Value = serde_json::from_str(&got[0].1).unwrap();
    assert_eq!(payload["windows"][0]["key"], "five_hour");
}

#[tokio::test]
async fn a_body_without_rate_limits_changes_nothing() {
    let f = fixture();
    save(&f.db, &[room("r1", vec![harness("h1", "claude", "main")])]);
    let token = f.db.ensure_room_token("r1", 1).unwrap();
    let (base, state, log) = serve(Arc::clone(&f.db)).await;

    let ok = reqwest::Client::new()
        .post(format!("{base}/api/harness/plan-usage"))
        .bearer_auth(&token)
        .json(&json!({ "model": { "id": "x" } }))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 204);
    assert!(state.plan_usage.snapshot(now_ms()).is_none());
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_body_that_is_not_json_still_answers_no_content() {
    let f = fixture();
    save(&f.db, &[room("r1", vec![harness("h1", "claude", "main")])]);
    let token = f.db.ensure_room_token("r1", 1).unwrap();
    let (base, state, log) = serve(Arc::clone(&f.db)).await;

    let ok = reqwest::Client::new()
        .post(format!("{base}/api/harness/plan-usage"))
        .bearer_auth(&token)
        .body("not json at all")
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), 204);
    assert!(state.plan_usage.snapshot(now_ms()).is_none());
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_unchanged_repeat_is_stored_but_not_broadcast_again() {
    let f = fixture();
    save(&f.db, &[room("r1", vec![harness("h1", "claude", "main")])]);
    let token = f.db.ensure_room_token("r1", 1).unwrap();
    let (base, _state, log) = serve(Arc::clone(&f.db)).await;
    let http = reqwest::Client::new();

    for _ in 0..2 {
        let ok = http
            .post(format!("{base}/api/harness/plan-usage"))
            .bearer_auth(&token)
            .json(&status_line())
            .send()
            .await
            .unwrap();
        assert_eq!(ok.status(), 204);
    }
    assert_eq!(log.lock().unwrap().len(), 1);
}
