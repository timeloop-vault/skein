//! The permission hook route against a structured harness (#937): the ACP
//! request is the one signal, so the plugin's ping for the same dialog is
//! answered 204 and nothing more. Over real HTTP, with the phase tap and the
//! event sink wired.

use std::sync::Arc;

use serde_json::json;
use skein_proto::rooms::FrontEnd;

use super::auth;
use super::phase_tap::PhaseTap;
use super::state::AgentApiState;
use super::tests::{fixture, harness, room, save};
use crate::event_sink::EventSink;
use crate::harness_phase::test_support::RecordingSink;
use crate::harness_phase::{ActivityPhase, PhaseService};
use crate::room_store::RoomStore;

struct NoEvents;

impl EventSink for NoEvents {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

struct Served {
    _f: super::tests::Fixture,
    base: String,
    token: String,
    phase: Arc<PhaseService>,
    /// What the agent API emitted (`skein://harness-permission` among it).
    events: Arc<RecordingSink>,
}

/// Room `r1` with one claude harness `h1` (a tool harness: `cmd` is `claude`)
/// on the given front end, served over HTTP with a tap and an event sink.
async fn serve(front_end: Option<FrontEnd>) -> Served {
    let f = fixture();
    let mut h = harness("h1", "claude", "main");
    h.cmd = Some(vec!["claude".to_owned()]);
    h.front_end = front_end;
    let rooms = vec![room("r1", vec![h])];
    save(&f.db, &rooms);
    let token = f.db.ensure_room_token("r1", 1).unwrap();
    let store = RoomStore::new(Arc::clone(&f.db), Arc::new(NoEvents));
    store.fill(rooms).unwrap();
    let phase = PhaseService::test_new();
    phase.spawned("h1", "r1", true);
    let events = Arc::new(RecordingSink::default());

    crate::tls::install_rustls_provider();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut state = AgentApiState::for_test(Arc::clone(&f.db));
    state.events = Some(events.clone());
    state.phase_tap = Some(PhaseTap {
        service: Arc::clone(&phase),
        rooms: store,
        hermes_work: None,
    });
    tokio::spawn(super::http::serve(listener, Arc::new(state)));
    Served {
        _f: f,
        base: format!("http://127.0.0.1:{port}"),
        token,
        phase,
        events,
    }
}

impl Served {
    async fn ping(&self) -> reqwest::StatusCode {
        reqwest::Client::new()
            .post(format!("{}/api/harness/permission", self.base))
            .bearer_auth(&self.token)
            .header(auth::HARNESS_HEADER, "h1")
            .json(&json!({
                "tool_name": "Bash", "agent_type": "general", "agent_id": "sub-1"
            }))
            .send()
            .await
            .unwrap()
            .status()
    }

    fn permission_events(&self) -> Vec<(String, String)> {
        self.events
            .events()
            .into_iter()
            .filter(|(e, _)| e == "skein://harness-permission")
            .collect()
    }
}

#[tokio::test]
async fn a_ping_for_a_structured_harness_is_204_and_touches_nothing() {
    let s = serve(Some(FrontEnd::Structured)).await;
    let before = s.phase.get("h1").unwrap();

    assert_eq!(s.ping().await, 204);

    assert_eq!(s.phase.get("h1").unwrap(), before, "the phase is untouched");
    assert_eq!(s.phase.get("h1").unwrap().phase, ActivityPhase::Spawning);
    assert!(
        s.permission_events().is_empty(),
        "no skein://harness-permission: {:?}",
        s.events.events()
    );
}

#[tokio::test]
async fn the_same_ping_for_a_pty_harness_still_opens_permission_and_emits() {
    // The half `phase_tap/tests.rs` covers at the state level, here over HTTP
    // so the two records differ in nothing but the front end.
    let s = serve(Some(FrontEnd::Pty)).await;
    assert_eq!(s.ping().await, 204);
    let a = s.phase.get("h1").unwrap();
    assert_eq!(a.phase, ActivityPhase::Permission);
    assert_eq!(a.permission_tool.as_deref(), Some("Bash"));
    assert_eq!(s.permission_events().len(), 1);

    // And a record with no front end stored (every older record) is a PTY one.
    let s = serve(None).await;
    assert_eq!(s.ping().await, 204);
    assert_eq!(s.phase.get("h1").unwrap().phase, ActivityPhase::Permission);
    assert_eq!(s.permission_events().len(), 1);
}

#[tokio::test]
async fn the_state_level_gate_reads_the_stored_record() {
    // `phase_permission` alone (what the route calls second) also drops it,
    // so a caller other than the route cannot feed the machine either.
    let f = fixture();
    let mut h = harness("h1", "claude", "main");
    h.cmd = Some(vec!["claude".to_owned()]);
    h.front_end = Some(FrontEnd::Structured);
    let store = RoomStore::new(Arc::clone(&f.db), Arc::new(NoEvents));
    store.fill(vec![room("r1", vec![h])]).unwrap();
    let phase = PhaseService::test_new();
    phase.spawned("h1", "r1", true);
    let mut state = AgentApiState::for_test(Arc::clone(&f.db));
    state.phase_tap = Some(PhaseTap {
        service: Arc::clone(&phase),
        rooms: store,
        hermes_work: None,
    });
    assert!(state.is_structured_harness("r1", "h1"));
    assert!(!state.is_structured_harness("r1", "ghost"));
    assert!(!state.is_structured_harness("ghost", "h1"));
    state.phase_permission("r1", "h1", Some("Bash"), None, None, None);
    assert_eq!(phase.get("h1").unwrap().phase, ActivityPhase::Spawning);
}
