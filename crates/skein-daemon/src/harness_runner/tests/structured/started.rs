//! The `harness-started` event of a structured start (#974): one per new
//! session, saying resumed or fresh and who asked.

use std::sync::mpsc;

use skein_proto::harness_started::{HARNESS_STARTED_EVENT, StartInitiator, StartKind};

use super::*;
use crate::harness_argv::ProbeAnswer;
use crate::harness_runner::started::structured_start_kind;

/// Every `harness-started` payload so far, oldest first.
fn started(fx: &Fx) -> Vec<Value> {
    fx.events
        .0
        .lock()
        .iter()
        .filter(|(name, _)| name == HARNESS_STARTED_EVENT)
        .map(|(_, json)| serde_json::from_str(json).unwrap())
        .collect()
}

/// The whole payload of one event, apart from the `seq` envelope.
#[track_caller]
fn assert_event(e: &Value, start: &str, initiator: &str, session_id: Option<&str>, dropped: bool) {
    assert_eq!(e["roomId"], "r1", "{e}");
    assert_eq!(e["harnessId"], "h1", "{e}");
    assert_eq!(e["start"], start, "{e}");
    assert_eq!(e["initiator"], initiator, "{e}");
    assert_eq!(e["sessionId"].as_str(), session_id, "{e}");
    assert_eq!(e["sessionDropped"], dropped, "{e}");
    assert!(e["seq"].as_u64().is_some(), "the seq envelope: {e}");
}

/// [`structured_fixture`] with a stored session id; the probe answers `exists`
/// (or fails when `None`).
fn with_session(session: &str, exists: Option<bool>) -> (Fx, Arc<FakeState>) {
    let (fx, state) = structured_fixture();
    fx.runner().set_session_probe(Arc::new(move |_| {
        exists.ok_or_else(|| "probe failed".to_owned())
    }));
    let session = session.to_owned();
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| h.session_id = Some(session))
        .unwrap();
    (fx, state)
}

fn ensure_as(fx: &Fx, initiator: StartInitiator) -> EnsureError {
    let req = EnsureRequest {
        room_id: "r1".to_owned(),
        harness_id: "h1".to_owned(),
        rows: 24,
        cols: 80,
        env_profile: None,
        restart: false,
        expect_cmd: None,
        expect_launch: None,
        initiator,
    };
    fx.runner()
        .ensure_running(&req, None)
        .err()
        .expect("a structured ensure is always refused")
}

/// Runs the session under its own id whatever it was asked to load.
struct OtherIdLauncher(Arc<FakeState>);

impl StructuredLauncher for OtherIdLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        FakeLauncher(Arc::clone(&self.0)).resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        assert_eq!(spec.resume.as_deref(), Some("old"), "a load was asked");
        let mut spec = spec.clone();
        spec.resume = None;
        FakeLauncher(Arc::clone(&self.0)).start(&spec, events)
    }
}

#[test]
fn a_start_with_no_stored_session_is_fresh() {
    let (fx, _state) = structured_fixture();
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_event(&events[0], "fresh", "reconcile", Some("adapter-1"), false);
}

#[test]
fn a_loaded_stored_session_is_resumed() {
    let (fx, _state) = with_session("old", Some(true));
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_event(&events[0], "resumed", "reconcile", Some("old"), false);
}

#[test]
fn a_load_that_comes_back_under_another_id_is_fresh_and_not_dropped() {
    let (fx, state) = with_session("old", Some(true));
    fx.runner()
        .set_structured_launcher(Arc::new(OtherIdLauncher(Arc::clone(&state))));
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_event(&events[0], "fresh", "reconcile", Some("adapter-1"), false);
}

#[test]
fn a_missing_stored_session_is_fresh_and_dropped() {
    let (fx, _state) = with_session("gone", Some(false));
    fx.runner().reconcile_now();
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_event(&events[0], "fresh", "reconcile", Some("adapter-1"), true);
}

#[test]
fn an_unknown_probe_loads_the_stored_session_and_keeps_its_id() {
    let (fx, state) = with_session("kept", None);
    fx.runner().reconcile_now();
    assert_eq!(state.attempts.lock()[0].resume.as_deref(), Some("kept"));
    assert_eq!(stored(&fx).session_id.as_deref(), Some("kept"));
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_event(&events[0], "resumed", "reconcile", Some("kept"), false);
}

#[test]
fn an_unknown_probe_whose_load_is_refused_fails_the_start_and_keeps_the_id() {
    let (fx, state) = with_session("kept", None);
    *state.fail.lock() = Some(SessionError::Acp(
        "session/load",
        AcpError::Rpc {
            code: -32002,
            message: "Resource not found".to_owned(),
        },
    ));
    fx.runner().reconcile_now();
    fx.runner().reconcile_now();

    // One attempt, the load: no new session is opened in its place.
    assert_eq!(state.starts(), 1);
    assert_eq!(state.attempts.lock()[0].resume.as_deref(), Some("kept"));
    assert_eq!(stored(&fx).session_id.as_deref(), Some("kept"));
    assert!(started(&fx).is_empty(), "{:?}", started(&fx));
    assert_eq!(phase(&fx), Some(ActivityPhase::Exited));
    assert!(fx.runner().structured_start_error("h1").is_some());

    // A later start whose check answers missing opens a new one.
    *state.fail.lock() = None;
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    assert_eq!(state.attempts.lock()[1].resume, None);
    assert_eq!(stored(&fx).session_id.as_deref(), Some("adapter-1"));
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_event(&events[0], "fresh", "reconcile", Some("adapter-1"), true);
}

#[test]
fn the_initiator_is_the_requests_own() {
    for (initiator, name) in [
        (StartInitiator::View, "view"),
        (StartInitiator::Agent, "agent"),
    ] {
        let (fx, _state) = structured_fixture();
        assert_eq!(ensure_as(&fx, initiator).code(), "structured");
        let events = started(&fx);
        assert_eq!(events.len(), 1, "{events:?}");
        assert_event(&events[0], "fresh", name, Some("adapter-1"), false);
    }
}

#[test]
fn an_ensure_of_a_running_session_emits_nothing_more() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    assert_eq!(ensure_as(&fx, StartInitiator::View).code(), "structured");
    assert_eq!(ensure_as(&fx, StartInitiator::Agent).code(), "structured");
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    let events = started(&fx);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0]["initiator"], "reconcile");
}

#[test]
fn a_start_refused_for_folder_trust_emits_nothing() {
    let (fx, state) = structured_fixture();
    fx.runner()
        .set_folder_trust(Arc::new(|_, _| FolderTrust::Untrusted));
    fx.runner().reconcile_now();
    ensure_as(&fx, StartInitiator::View);
    assert_eq!(state.starts(), 0);
    let events = started(&fx);
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn a_failed_start_emits_nothing() {
    let (fx, state) = structured_fixture();
    *state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    fx.runner().reconcile_now();
    assert_eq!(ensure_as(&fx, StartInitiator::View).code(), "spawn_failed");
    assert_eq!(state.starts(), 2);
    let events = started(&fx);
    assert!(events.is_empty(), "{events:?}");
}

#[test]
fn a_session_refused_after_it_started_emits_nothing() {
    let (fx, state) = structured_fixture();
    let (in_start, entered) = mpsc::channel::<()>();
    let (go, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    fx.runner().pause_points.lock().insert(
        "before_structured_start",
        Arc::new(move || {
            in_start.send(()).unwrap();
            released.lock().recv().unwrap();
        }),
    );
    let runner = Arc::clone(fx.runner());
    std::thread::scope(|s| {
        let starting = s.spawn(|| runner.reconcile_now());
        entered.recv().unwrap();
        // The record stops wanting it while the start is held.
        exec(&fx, run(DesiredRun::Stopped));
        go.send(()).unwrap();
        starting.join().unwrap();
    });
    assert_eq!(state.starts(), 1, "the adapter did start");
    assert!(fx.runner().structured_info("h1").is_none());
    let events = started(&fx);
    assert!(events.is_empty(), "{events:?}");
}

fn run(run: DesiredRun) -> RoomCommand {
    RoomCommand::SetHarnessRun {
        room_id: "r1".to_owned(),
        harness_id: "h1".to_owned(),
        run,
    }
}

#[test]
fn every_new_session_gets_its_own_event() {
    let (fx, state) = structured_fixture();
    fx.runner().set_session_probe(Arc::new(|_| Ok(true)));
    fx.runner().reconcile_now();
    exec(&fx, run(DesiredRun::Stopped));
    fx.runner().reconcile_now();
    assert_eq!(started(&fx).len(), 1, "a stop starts nothing");
    exec(&fx, run(DesiredRun::Running));
    fx.runner().reconcile_now();
    restart(&fx);
    fx.runner().reconcile_now();

    assert_eq!(state.starts(), 3);
    let events = started(&fx);
    assert_eq!(events.len(), 3, "{events:?}");
    assert_event(&events[0], "fresh", "reconcile", Some("adapter-1"), false);
    assert_event(&events[1], "resumed", "reconcile", Some("adapter-1"), false);
    assert_event(&events[2], "resumed", "reconcile", Some("adapter-1"), false);
}

#[test]
fn the_start_kind_and_the_drop_follow_the_load_and_the_probe() {
    use ProbeAnswer::{Exists, Missing, Unknown};
    use StartKind::{Fresh, Resumed};

    // (resume asked, stored, returned, probe) => (kind, dropped)
    let cases = [
        (false, None, "new", None, (Fresh, false)),
        (true, Some("old"), "old", Some(Exists), (Resumed, false)),
        (true, Some("old"), "new", Some(Exists), (Fresh, false)),
        (false, Some("old"), "new", Some(Missing), (Fresh, true)),
        (false, Some("old"), "new", Some(Unknown), (Fresh, false)),
        (true, Some("old"), "old", Some(Unknown), (Resumed, false)),
        // Not asked to load: the same id coming back is no resume.
        (false, Some("old"), "old", Some(Unknown), (Fresh, false)),
    ];
    for (asked, stored, returned, probe, want) in cases {
        assert_eq!(
            structured_start_kind(asked, stored, returned, probe),
            want,
            "asked {asked}, stored {stored:?}, returned {returned}, probe {probe:?}"
        );
    }
}
