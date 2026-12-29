//! A structured session's generations (#937): what an old session can still
//! reach after a stop or a restart, a start waiting for the old adapter's
//! stop, a view's detach and the stored start failure. Over the parent
//! module's fake launcher and daemon.

use std::sync::mpsc::{self, Receiver};

use super::*;
use crate::acp::ElicitationOutcome;
use crate::harness_kind::HarnessKind;
use crate::harness_runner::adapters::AttachSpec;

fn raise(events: &Arc<dyn SessionEvents>, id: i64, tool: &str) {
    events.permission_requested(PendingPermission {
        request_id: json!(id),
        tool_call_id: format!("tc-{tool}"),
        title: None,
        tool_name: Some(tool.to_owned()),
        parent_tool_use_id: None,
        options: vec![(
            "allow".to_owned(),
            "Allow".to_owned(),
            "allow_once".to_owned(),
        )],
    });
}

fn pending(fx: &Fx) -> Vec<Value> {
    fx.daemon
        .structured
        .pending("h1")
        .into_iter()
        .map(|d| d.request_id)
        .collect()
}

// ---- an old session cannot reach the sink --------------------------------------

#[test]
fn an_old_session_cannot_reach_the_sink_after_a_stop() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    fx.runner().reconcile_now();
    let old = state.events(0);
    assert!(fx.runner().stop_harness("h1"));
    assert_eq!(*sink.0.lock(), ["ended h1"]);

    // What its reader thread still drains after the stop goes nowhere.
    raise(&old, 1, "Bash");
    old.permission_cancelled(&json!(1));
    assert_eq!(*sink.0.lock(), ["ended h1"], "no request, no cancel");
}

#[test]
fn an_old_session_cannot_touch_the_dialogs_or_phase_of_its_replacement() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    let old = state.events(0);
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);

    let new = state.events(1);
    raise(&new, 7, "Edit");
    assert_eq!(pending(&fx), [json!(7)]);
    assert_eq!(phase(&fx), Some(ActivityPhase::Permission));

    // A request the old reader still delivers opens no dialog of its own, and
    // its withdrawal of the same id cannot close the new session's dialog.
    raise(&old, 8, "Bash");
    old.permission_cancelled(&json!(7));
    assert_eq!(pending(&fx), [json!(7)]);
    assert_eq!(phase(&fx), Some(ActivityPhase::Permission));
    assert_eq!(
        fx.daemon
            .phase
            .get("h1")
            .unwrap()
            .permission_tool
            .as_deref(),
        Some("Edit")
    );
}

/// Pinned by `restart_stops_the_old_session_and_starts_a_new_one` in the
/// parent module ("The old session's late end does not touch the new one");
/// this one adds the dialogs and the entry's own record of the end.
#[test]
fn the_late_end_of_an_old_session_leaves_the_new_one_live_with_its_dialogs() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    let old = state.events(0);
    restart(&fx);
    fx.runner().reconcile_now();
    raise(&state.events(1), 7, "Edit");

    old.ended(SessionEnd {
        exit_code: Some(1),
        reason: EndReason::Exited,
    });
    assert!(fx.runner().structured_live("h1"));
    assert!(fx.runner().structured_info("h1").unwrap().ended.is_none());
    assert_eq!(phase(&fx), Some(ActivityPhase::Permission));
    assert_eq!(pending(&fx), [json!(7)]);
}

// ---- a start waits for the old adapter's stop ------------------------------------

/// Wraps a fake handle; the first one's `stop` blocks until released, and
/// every `stop` that returns is counted. With `not_pending`, every permission
/// answer reports that the request is no longer pending, as a connection does
/// that lost the race to another answer or to the agent's own cancel.
struct SlowStop {
    not_pending: bool,
    inner: Box<dyn StructuredHandle>,
    hold: Mutex<Option<Receiver<()>>>,
    stopped: Arc<AtomicUsize>,
}

impl StructuredHandle for SlowStop {
    fn session_id(&self) -> String {
        self.inner.session_id()
    }
    fn is_live(&self) -> bool {
        self.inner.is_live()
    }
    fn send_prompt(
        &self,
        text: &str,
        images: Vec<skein_proto::request::PromptImage>,
    ) -> Result<u64, AcpError> {
        self.inner.send_prompt(text, images)
    }
    fn answer_permission(&self, id: &Value, outcome: &PermissionOutcome) -> Result<(), AcpError> {
        if self.not_pending {
            return Err(AcpError::NotPending);
        }
        self.inner.answer_permission(id, outcome)
    }
    fn answer_elicitation(&self, id: &Value, outcome: &ElicitationOutcome) -> Result<(), AcpError> {
        self.inner.answer_elicitation(id, outcome)
    }
    fn cancel_turn(&self) -> Result<(), AcpError> {
        self.inner.cancel_turn()
    }
    fn set_config_option(
        &self,
        id: &str,
        value: &str,
    ) -> Result<Option<Vec<skein_proto::harness_update::ConfigOption>>, AcpError> {
        self.inner.set_config_option(id, value)
    }
    fn stop(&self) {
        let hold = self.hold.lock().take();
        if let Some(release) = hold {
            let _ = release.recv();
        }
        self.inner.stop();
        self.stopped.fetch_add(1, Ordering::SeqCst);
    }
}

struct SlowStopLauncher {
    not_pending: bool,
    inner: FakeLauncher,
    hold_first: Mutex<Option<Receiver<()>>>,
    stopped: Arc<AtomicUsize>,
    /// How many `stop`s had returned when each `start` was called.
    stopped_at_start: Arc<Mutex<Vec<usize>>>,
}

impl StructuredLauncher for SlowStopLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        self.inner.resolve(s, e)
    }

    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        self.stopped_at_start
            .lock()
            .push(self.stopped.load(Ordering::SeqCst));
        let inner = self.inner.start(spec, events)?;
        Ok(Box::new(SlowStop {
            not_pending: self.not_pending,
            inner,
            hold: Mutex::new(self.hold_first.lock().take()),
            stopped: Arc::clone(&self.stopped),
        }))
    }
}

/// The reconcile stops a session the record no longer wants on a background
/// thread; a new start of the same harness (same Claude session id, so it must
/// not overlap the old adapter) waits for that stop under the spawn gate. The
/// ordering is checked by what the launcher saw at its second `start`; the one
/// timed wait only asserts "not yet", so a slow machine cannot fail it.
#[test]
fn a_start_waits_for_the_background_stop_of_the_previous_session() {
    let (fx, state) = structured_fixture();
    let (release, hold) = mpsc::channel::<()>();
    let seen = Arc::new(Mutex::new(Vec::new()));
    fx.runner()
        .set_structured_launcher(Arc::new(SlowStopLauncher {
            not_pending: false,
            inner: FakeLauncher(Arc::clone(&state)),
            hold_first: Mutex::new(Some(hold)),
            stopped: Arc::new(AtomicUsize::new(0)),
            stopped_at_start: Arc::clone(&seen),
        }));
    fx.runner().reconcile_now();
    assert_eq!(*seen.lock(), [0]);

    // The record stops wanting it: the session goes to a background stop that
    // blocks, and the entry is gone at once.
    exec(
        &fx,
        RoomCommand::SetHarnessRun {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            run: DesiredRun::Stopped,
        },
    );
    assert!(fx.runner().structured_info("h1").is_none());
    exec(
        &fx,
        RoomCommand::SetHarnessRun {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            run: DesiredRun::Running,
        },
    );

    let runner = Arc::clone(fx.runner());
    let starter = std::thread::spawn(move || runner.reconcile_now());
    // Not yet: the start is held behind the old stop. (If the start raced
    // ahead this fails; the converse, a slow thread, cannot fail it.)
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(*seen.lock(), [0], "the second start waits for the old stop");
    assert!(!starter.is_finished());

    release.send(()).unwrap();
    starter.join().unwrap();
    assert!(wait_until(|| seen.lock().len() == 2));
    assert_eq!(*seen.lock(), [0, 1], "the old stop had returned first");
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(state.stops(0), 1);
}

/// The connection's `NotPending` reaches the permission bookkeeping as a lost
/// race (`AnswerError::NotPending`), not as a write failure.
#[test]
fn an_answer_the_session_reports_as_not_pending_is_unknown_request_and_clears_the_dialog() {
    let (fx, state) = structured_fixture();
    fx.runner()
        .set_structured_launcher(Arc::new(SlowStopLauncher {
            not_pending: true,
            inner: FakeLauncher(Arc::clone(&state)),
            hold_first: Mutex::new(None),
            stopped: Arc::new(AtomicUsize::new(0)),
            stopped_at_start: Arc::new(Mutex::new(Vec::new())),
        }));
    fx.runner().reconcile_now();
    raise(&state.events(0), 7, "Bash");
    assert_eq!(phase(&fx), Some(ActivityPhase::Permission));

    let err = fx
        .daemon
        .structured
        .answer(
            "h1",
            &json!(7),
            &PermissionOutcome::Selected("allow".into()),
        )
        .unwrap_err();
    assert_eq!(err.code(), "unknown_request");
    assert_eq!(pending(&fx), Vec::<Value>::new());
    assert_eq!(phase(&fx), Some(ActivityPhase::Running));
    assert!(fx.runner().structured_live("h1"), "the session is fine");
}

// ---- a view's detach ---------------------------------------------------------------

fn attach_claude(fx: &Fx) {
    fx.runner().adapters.attach(&AttachSpec {
        harness_id: "h1",
        room_id: "r1",
        kind: HarnessKind::Claude,
        cwd: &fx.work.to_string_lossy(),
        session_id: Some("s"),
        opencode_port: None,
        sidecar_generation: None,
        program: Some("claude"),
        hermes_profile: None,
        hermes_hooks: false,
        fresh_process: true,
        runs_tool: true,
    });
}

#[test]
fn a_views_detach_keeps_the_adapters_of_a_structured_session() {
    let (fx, _state) = structured_fixture();
    fx.runner().reconcile_now();
    assert!(fx.runner().pty_id("h1").is_none());
    assert!(fx.daemon.claude.is_attached("h1"));

    fx.runner().release_events("h1");
    assert!(
        fx.daemon.claude.is_attached("h1"),
        "the tail is the runner's"
    );
    assert!(fx.runner().structured_live("h1"));
}

#[test]
fn a_views_detach_still_detaches_for_good_when_there_is_neither_pty_nor_session() {
    let (fx, _state) = structured_fixture();
    fx.runner().reconcile_now();
    assert!(fx.runner().stop_harness("h1"));
    attach_claude(&fx);
    assert!(fx.daemon.claude.is_attached("h1"), "a view's own attach");
    assert!(fx.runner().pty_id("h1").is_none());
    assert!(fx.runner().structured_info("h1").is_none());

    fx.runner().release_events("h1");
    assert!(!fx.daemon.claude.is_attached("h1"));
}

// ---- the stored start failure ---------------------------------------------------------

fn failed_start() -> (Fx, Arc<FakeState>) {
    let (fx, state) = structured_fixture();
    *state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    fx.runner().reconcile_now();
    assert!(fx.runner().structured_start_error("h1").is_some());
    (fx, state)
}

#[test]
fn the_stored_start_failure_is_cleared_by_a_stop() {
    let (fx, _state) = failed_start();
    let why = fx.runner().structured_start_error("h1").unwrap();
    assert!(why.contains("claude-agent-acp was not found"), "{why}");
    // There is no session to stop, but the message is void all the same.
    assert!(!fx.runner().stop_harness("h1"));
    assert_eq!(fx.runner().structured_start_error("h1"), None);
}

#[test]
fn the_stored_start_failure_is_cleared_by_a_switch_back_to_the_pty() {
    let (fx, state) = failed_start();
    front_end(&fx, FrontEnd::Pty);
    fx.runner().reconcile_now();
    assert_eq!(fx.runner().structured_start_error("h1"), None);
    assert!(fx.runner().pty_id("h1").is_some(), "the PTY started");
    assert_eq!(state.starts(), 1, "the adapter was not tried again");
}

// ---- a permission request during the start ----------------------------------------

/// Asks for a permission inside `start`, then optionally fails it; keeps what
/// the request was answered with.
struct AsksInStart {
    state: Arc<FakeState>,
    fail: bool,
    taken: Arc<Mutex<Vec<bool>>>,
}

impl StructuredLauncher for AsksInStart {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        FakeLauncher(Arc::clone(&self.state)).resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        let taken = events.permission_requested(PendingPermission {
            request_id: json!(1),
            tool_call_id: "tc-early".to_owned(),
            title: None,
            tool_name: None,
            parent_tool_use_id: None,
            options: Vec::new(),
        });
        self.taken.lock().push(taken);
        if self.fail {
            return Err(SessionError::Adapter(AdapterError::NotFound));
        }
        FakeLauncher(Arc::clone(&self.state)).start(spec, events)
    }
}

/// Starts `h1` through [`AsksInStart`] and returns what its request got.
fn ask_in_start(fx: &Fx, state: &Arc<FakeState>, fail: bool) -> Vec<bool> {
    let taken = Arc::new(Mutex::new(Vec::new()));
    fx.runner().set_structured_launcher(Arc::new(AsksInStart {
        state: Arc::clone(state),
        fail,
        taken: Arc::clone(&taken),
    }));
    fx.runner().reconcile_now();
    taken.lock().clone()
}

#[test]
fn a_permission_request_during_the_start_is_not_taken() {
    let (fx, state) = structured_fixture();
    assert_eq!(ask_in_start(&fx, &state, false), [false]);
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(pending(&fx), Vec::<Value>::new());
    assert_ne!(phase(&fx), Some(ActivityPhase::Permission));
}

#[test]
fn a_failed_start_after_a_permission_request_leaves_none_pending() {
    let (fx, state) = structured_fixture();
    assert_eq!(ask_in_start(&fx, &state, true), [false]);
    assert!(fx.runner().structured_start_error("h1").is_some());
    assert_eq!(pending(&fx), Vec::<Value>::new());
    assert_eq!(phase(&fx), Some(ActivityPhase::Exited));
}

/// A sink that had taken the request is told to drop it.
#[test]
fn a_failed_start_ends_the_session_at_the_permission_sink() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    assert_eq!(ask_in_start(&fx, &state, true), [true]);
    assert_eq!(*sink.0.lock(), ["requested h1 tc-early", "ended h1"]);
}
