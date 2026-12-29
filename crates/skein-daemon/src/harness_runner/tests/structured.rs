//! The runner starts, observes and stops a structured claude harness (#937)
//! from its record, through a fake launcher: no adapter, no real process.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use skein_proto::harness_update::ConfigOption;
use skein_proto::room_commands::RoomCommand;
use skein_proto::rooms::{DesiredRun, FrontEnd, LaunchMode};

use super::*;
use crate::acp::{AcpError, ElicitationOutcome, PermissionOutcome};
use crate::harness_phase::{ActivityPhase, ClientPhaseInput};
use crate::harness_runner::{
    Programs, Refusal, StructuredHandle, StructuredLauncher, StructuredPermissionSink,
};
use crate::prompt_delivery::StructuredPort;
use crate::spawn_settings::SpawnSettings;
use crate::structured::adapter::AdapterError;
use crate::structured::events::{EndReason, PendingPermission, SessionEnd, SessionEvents};
use crate::structured::session::{SessionError, SessionSpec};
use crate::structured::trust::FolderTrust;

mod agent;
mod agent_gone;
mod early_prompt;
mod folder_trust;
mod folder_trust_removal;
mod folder_trust_start;
mod gate;
mod images;
mod lifecycle;
mod options;
mod options_overlay;
mod question_requests;
mod questions;
mod requests;
mod started;
mod stream;
mod trust;

#[derive(Default)]
struct FakeHandle {
    session_id: String,
    dead: AtomicBool,
    stops: AtomicUsize,
    cancels: AtomicUsize,
    prompts: Mutex<Vec<String>>,
    /// The images of each of those prompts (#1170).
    images: Mutex<Vec<Vec<skein_proto::request::PromptImage>>>,
    /// When set, `send_prompt` signals on the sender, waits for the receiver,
    /// then fails.
    prompt_gate: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    answers: Mutex<Vec<(Value, PermissionOutcome)>>,
    elicitations: Mutex<Vec<(Value, ElicitationOutcome)>>,
    config: Vec<ConfigOption>,
    /// Every `set_config_option` that reached the handle.
    config_sets: Mutex<Vec<(String, String)>>,
    /// What the next one answers; `Ok(None)` when unset.
    config_reply: Mutex<Option<Result<Option<Vec<ConfigOption>>, AcpError>>>,
    /// When set, `set_config_option` signals on the sender, then waits for
    /// the receiver before answering.
    config_gate: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

impl StructuredHandle for Arc<FakeHandle> {
    fn set_config_option(
        &self,
        id: &str,
        value: &str,
    ) -> Result<Option<Vec<ConfigOption>>, AcpError> {
        if self.dead.load(Ordering::SeqCst) {
            return Err(AcpError::Closed);
        }
        self.config_sets
            .lock()
            .push((id.to_owned(), value.to_owned()));
        if let Some((started, release)) = self.config_gate.lock().take() {
            started.send(()).unwrap();
            release.recv().unwrap();
        }
        self.config_reply.lock().clone().unwrap_or(Ok(None))
    }
    fn session_id(&self) -> String {
        self.session_id.clone()
    }
    fn initial_config_options(&self) -> Vec<ConfigOption> {
        self.config.clone()
    }
    fn is_live(&self) -> bool {
        !self.dead.load(Ordering::SeqCst)
    }
    fn send_prompt(
        &self,
        text: &str,
        images: Vec<skein_proto::request::PromptImage>,
    ) -> Result<u64, AcpError> {
        self.prompts.lock().push(text.to_owned());
        self.images.lock().push(images);
        if let Some((started, release)) = self.prompt_gate.lock().take() {
            started.send(()).unwrap();
            release.recv().unwrap();
            return Err(AcpError::Closed);
        }
        Ok(1)
    }
    fn answer_permission(&self, id: &Value, outcome: &PermissionOutcome) -> Result<(), AcpError> {
        // Like the real session: a dead connection refuses writes.
        if self.dead.load(Ordering::SeqCst) {
            return Err(AcpError::Closed);
        }
        self.answers.lock().push((id.clone(), outcome.clone()));
        Ok(())
    }
    fn answer_elicitation(&self, id: &Value, outcome: &ElicitationOutcome) -> Result<(), AcpError> {
        if self.dead.load(Ordering::SeqCst) {
            return Err(AcpError::Closed);
        }
        self.elicitations.lock().push((id.clone(), outcome.clone()));
        Ok(())
    }
    fn cancel_turn(&self) -> Result<(), AcpError> {
        if self.dead.load(Ordering::SeqCst) {
            return Err(AcpError::Closed);
        }
        self.cancels.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn stop(&self) {
        self.stops.fetch_add(1, Ordering::SeqCst);
        self.dead.store(true, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct FakeState {
    /// Every `start`, failed or not.
    attempts: Mutex<Vec<SessionSpec>>,
    events: Mutex<Vec<Arc<dyn SessionEvents>>>,
    handles: Mutex<Vec<Arc<FakeHandle>>>,
    fail: Mutex<Option<SessionError>>,
    /// What each started handle reports as its start-time config options.
    config: Mutex<Vec<ConfigOption>>,
}

impl FakeState {
    fn starts(&self) -> usize {
        self.attempts.lock().len()
    }
    fn handle(&self, i: usize) -> Arc<FakeHandle> {
        Arc::clone(&self.handles.lock()[i])
    }
    fn events(&self, i: usize) -> Arc<dyn SessionEvents> {
        Arc::clone(&self.events.lock()[i])
    }
    fn stops(&self, i: usize) -> usize {
        self.handle(i).stops.load(Ordering::SeqCst)
    }
}

struct FakeLauncher(Arc<FakeState>);

impl StructuredLauncher for FakeLauncher {
    fn resolve(&self, _: &SpawnSettings, _: &[(OsString, OsString)]) -> Result<Programs, String> {
        Ok(Programs {
            adapter: "adapter".into(),
            claude: "claude".into(),
        })
    }

    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        self.0.attempts.lock().push(spec.clone());
        if let Some(e) = self.0.fail.lock().clone() {
            return Err(e);
        }
        let n = self.0.handles.lock().len() + 1;
        let handle = Arc::new(FakeHandle {
            // The real session keeps a resumed id and picks one otherwise.
            session_id: spec
                .resume
                .clone()
                .unwrap_or_else(|| format!("adapter-{n}")),
            config: self.0.config.lock().clone(),
            ..FakeHandle::default()
        });
        self.0.handles.lock().push(Arc::clone(&handle));
        self.0.events.lock().push(events);
        Ok(Box::new(handle))
    }
}

#[derive(Default)]
struct Sink(Mutex<Vec<String>>);

impl StructuredPermissionSink for Sink {
    fn requested(&self, id: &str, p: PendingPermission) -> bool {
        self.0
            .lock()
            .push(format!("requested {id} {}", p.tool_call_id));
        true
    }
    fn cancelled(&self, id: &str, request_id: &Value) {
        self.0.lock().push(format!("cancelled {id} {request_id}"));
    }
    fn session_ended(&self, id: &str) {
        self.0.lock().push(format!("ended {id}"));
    }
}

/// Ends the session inside `start`, as the real one can.
struct EndingLauncher(Arc<FakeState>);
impl StructuredLauncher for EndingLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        FakeLauncher(Arc::clone(&self.0)).resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        let handle = FakeLauncher(Arc::clone(&self.0)).start(spec, Arc::clone(&events))?;
        events.ended(SessionEnd {
            exit_code: Some(9),
            reason: EndReason::Exited,
        });
        Ok(handle)
    }
}

fn exec(fx: &Fx, cmd: RoomCommand) {
    let out = fx.daemon.rooms.execute("test", vec![cmd]).unwrap();
    assert!(out.refused.is_empty(), "{:?}", out.refused);
}

fn front_end(fx: &Fx, front_end: FrontEnd) {
    exec(
        fx,
        RoomCommand::SetHarnessFrontEnd {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            front_end,
        },
    );
}

fn restart(fx: &Fx) {
    exec(
        fx,
        RoomCommand::RestartHarness {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
        },
    );
}

fn stored(fx: &Fx) -> Harness {
    fx.daemon.rooms.find_harness("h1").unwrap().1
}

fn phase(fx: &Fx) -> Option<ActivityPhase> {
    fx.daemon.phase.get("h1").map(|a| a.phase)
}

/// A claude harness `h1` (PTY front end, played by a shell when a PTY is
/// spawned, no transcript for any session) with the fake launcher bound.
fn fixture() -> (Fx, Arc<FakeState>) {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness(
            "h1",
            "claude",
            Some(vec!["claude".to_owned()]),
            None,
        )],
    ));
    let state = Arc::new(FakeState::default());
    fx.runner()
        .set_structured_launcher(Arc::new(FakeLauncher(Arc::clone(&state))));
    // Never the developer's own `~/.claude.json`; `trust` puts the real
    // check back.
    fx.runner()
        .set_folder_trust(Arc::new(|_, _| FolderTrust::Trusted));
    (fx, state)
}

/// [`fixture`] switched to the structured front end.
fn structured_fixture() -> (Fx, Arc<FakeState>) {
    let (fx, state) = fixture();
    front_end(&fx, FrontEnd::Structured);
    (fx, state)
}

#[test]
fn reconcile_starts_a_wanted_structured_harness_and_wires_it_like_a_pty_claude() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();

    assert_eq!(state.starts(), 1);
    let spec = state.attempts.lock()[0].clone();
    assert_eq!(spec.resume, None, "a new session: the adapter picks its id");
    assert_eq!(spec.harness_id, "h1");
    assert_eq!(spec.cwd, fx.work);
    // The id the adapter chose is the record's, written back.
    assert_eq!(stored(&fx).session_id.as_deref(), Some("adapter-1"));
    let info = fx.runner().structured_info("h1").unwrap();
    assert_eq!(info.session_id, "adapter-1");
    assert!(info.ended.is_none());
    assert!(fx.runner().structured_live("h1"));
    // No PTY anywhere.
    assert!(fx.runner().pty_id("h1").is_none());
    assert_eq!(fx.runner().spawned_argv().len(), 0);
    // The phase machine was told, the tail is attached, and the gate's facts
    // read as watched: authoritative adapter, a launch signal, waiting.
    let a = fx.daemon.phase.get("h1").unwrap();
    assert_eq!(a.phase, ActivityPhase::Waiting);
    assert!(a.authoritative);
    assert!(a.launch_signal_at.is_some());
    assert_eq!(a.injected, info.injected);
    assert!(fx.daemon.claude.is_attached("h1"));
    // A second pass at the same spec starts nothing.
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
}

#[test]
fn a_stored_session_whose_transcript_exists_is_resumed_without_a_write_back() {
    let (fx, state) = structured_fixture();
    fx.runner().set_session_probe(Arc::new(|_| Ok(true)));
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| {
            h.session_id = Some("old".to_owned());
        })
        .unwrap();
    let revision = fx.daemon.rooms.rooms()[0].revision;
    fx.runner().reconcile_now();

    assert_eq!(state.attempts.lock()[0].resume.as_deref(), Some("old"));
    assert_eq!(stored(&fx).session_id.as_deref(), Some("old"));
    assert_eq!(fx.daemon.rooms.rooms()[0].revision, revision, "no write");
}

#[test]
fn a_stored_session_with_no_transcript_starts_new_and_replaces_the_id() {
    let (fx, state) = structured_fixture();
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| {
            h.session_id = Some("gone".to_owned());
        })
        .unwrap();
    fx.runner().reconcile_now();

    assert_eq!(state.attempts.lock()[0].resume, None);
    assert_eq!(stored(&fx).session_id.as_deref(), Some("adapter-1"));
}

#[test]
fn ensure_on_a_structured_record_starts_it_once_and_refuses_with_structured() {
    let (fx, state) = structured_fixture();
    let err = fx.ensure(false, None).err().expect("refused");
    assert_eq!(err, EnsureError::Refused(Refusal::Structured));
    assert_eq!(err.code(), "structured");
    assert_eq!(state.starts(), 1);
    assert!(fx.runner().pty_id("h1").is_none());
    assert!(fx.runner().spawned_argv().is_empty(), "no PTY");

    let err = fx.ensure(false, None).err().expect("refused");
    assert_eq!(err.code(), "structured");
    assert_eq!(state.starts(), 1, "the second ensure reuses the session");
    // And the reconcile after it has nothing to do.
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
}

#[test]
fn a_failed_start_leaves_no_entry_and_is_not_retried_until_the_spec_changes() {
    let (fx, state) = structured_fixture();
    *state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    fx.runner().reconcile_now();

    assert_eq!(state.starts(), 1);
    assert!(fx.runner().structured_info("h1").is_none());
    let why = fx.runner().structured_start_error("h1").unwrap();
    assert!(why.contains("claude-agent-acp was not found"), "{why}");
    assert_eq!(phase(&fx), Some(ActivityPhase::Exited));

    fx.runner().reconcile_now();
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1, "no hot retry");

    // A new generation tries again, and a success clears the message.
    *state.fail.lock() = None;
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    assert!(fx.runner().structured_live("h1"));
    assert!(fx.runner().structured_start_error("h1").is_none());
}

#[test]
fn a_client_ensure_after_a_failed_start_reports_it_and_tries_again() {
    let (fx, state) = structured_fixture();
    *state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    fx.runner().reconcile_now();
    let err = fx.ensure(false, None).err().expect("failed");
    assert_eq!(err.code(), "spawn_failed");
    assert_eq!(state.starts(), 2);
}

#[test]
fn a_session_that_ends_by_itself_reads_as_exited_and_stays_down() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    fx.runner().reconcile_now();
    state.events(0).ended(SessionEnd {
        exit_code: Some(2),
        reason: EndReason::Exited,
    });

    let a = fx.daemon.phase.get("h1").unwrap();
    assert_eq!(a.phase, ActivityPhase::Exited);
    assert_eq!(a.exit_code, Some(2));
    assert!(!fx.runner().structured_live("h1"));
    assert!(!StructuredPort::live(&**fx.runner(), "h1"));
    assert!(!StructuredPort::send_prompt(
        &**fx.runner(),
        "h1",
        "hi",
        Vec::new()
    ));
    assert!(fx.runner().structured_info("h1").unwrap().ended.is_some());
    assert_eq!(*sink.0.lock(), ["ended h1"]);
    // The adapter is reaped off the callback's thread.
    assert!(wait_until(|| state.stops(0) == 1));
    // The entry stays; nothing starts in its place.
    fx.runner().reconcile_now();
    let err = fx.ensure(false, None).err().unwrap();
    assert_eq!(err.code(), "structured");
    assert_eq!(state.starts(), 1);
}

#[test]
fn an_end_that_arrives_before_start_returns_is_delivered_after_the_entry_exists() {
    let (fx, state) = structured_fixture();
    fx.runner()
        .set_structured_launcher(Arc::new(EndingLauncher(Arc::clone(&state))));
    fx.runner().reconcile_now();
    let a = fx.daemon.phase.get("h1").unwrap();
    assert_eq!(a.phase, ActivityPhase::Exited);
    assert_eq!(a.exit_code, Some(9));
    assert!(!fx.runner().structured_live("h1"));
}

#[test]
fn stop_harness_stops_the_session_and_forgets_everything() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    fx.runner().reconcile_now();
    assert!(fx.runner().stop_harness("h1"));

    assert_eq!(state.stops(0), 1);
    assert!(fx.runner().structured_info("h1").is_none());
    assert!(fx.daemon.phase.get("h1").is_none());
    assert!(!fx.daemon.claude.is_attached("h1"));
    assert_eq!(*sink.0.lock(), ["ended h1"]);
    assert!(!fx.runner().stop_harness("h1"), "idempotent");
    assert_eq!(state.stops(0), 1);
}

#[test]
fn the_record_no_longer_wanting_it_stops_the_session() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    exec(
        &fx,
        RoomCommand::SetHarnessRun {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            run: DesiredRun::Stopped,
        },
    );
    assert!(fx.runner().structured_info("h1").is_none());
    assert!(wait_until(|| state.stops(0) == 1));
    assert!(fx.daemon.phase.get("h1").is_none());
    // A stopped harness is not started again; running it again is.
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    exec(
        &fx,
        RoomCommand::SetHarnessRun {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            run: DesiredRun::Running,
        },
    );
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    assert!(fx.runner().structured_live("h1"));
}

#[test]
fn archiving_the_room_stops_the_session() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    exec(
        &fx,
        RoomCommand::ArchiveRoom {
            room_id: "r1".to_owned(),
            closed_by: None,
        },
    );
    assert!(fx.runner().structured_info("h1").is_none());
    assert!(wait_until(|| state.stops(0) == 1));
}

#[test]
fn shutdown_stops_every_session() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    assert_eq!(fx.runner().live_harnesses().len(), 1);
    fx.runner().begin_shutdown();
    assert_eq!(fx.runner().stop_all(), 1);
    assert_eq!(state.stops(0), 1);
    assert!(fx.runner().structured_info("h1").is_none());
    // Nothing starts once it has begun.
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
}

#[test]
fn restart_stops_the_old_session_and_starts_a_new_one() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    assert_eq!(state.stops(0), 1);
    assert_eq!(state.stops(1), 0);
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 0);
    // The old session's late end does not touch the new one.
    state.events(0).ended(SessionEnd {
        exit_code: None,
        reason: EndReason::Stopped,
    });
    assert!(fx.runner().structured_live("h1"));
    assert_ne!(phase(&fx), Some(ActivityPhase::Exited));
}

#[test]
fn switching_the_front_end_replaces_the_process_of_the_old_kind() {
    let (fx, state) = fixture();
    fx.runner().reconcile_now();
    let first = fx.runner().pty_id("h1").expect("a PTY");
    assert_eq!(fx.runner().spawned_argv().len(), 1);

    front_end(&fx, FrontEnd::Structured);
    fx.runner().reconcile_now();
    assert!(fx.runner().pty_id("h1").is_none());
    assert!(wait_until(|| !fx.daemon.pty.is_alive(&first)));
    assert_eq!(state.starts(), 1);
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 1, "no second PTY");

    front_end(&fx, FrontEnd::Pty);
    fx.runner().reconcile_now();
    assert_eq!(state.stops(0), 1);
    assert!(fx.runner().structured_info("h1").is_none());
    let second = fx.runner().pty_id("h1").expect("a PTY again");
    assert!(fx.daemon.pty.is_alive(&second));
    assert_eq!(fx.runner().spawned_argv().len(), 2);
}

#[test]
fn switching_an_exited_pty_to_structured_starts_the_session_and_restart_replaces_it() {
    let (fx, state) = fixture();
    fx.runner().set_stand_in(exit_3_cmd());
    fx.runner().reconcile_now();
    let first = fx.runner().pty_id("h1").expect("a PTY");
    assert!(wait_until(|| fx.daemon.pty.exit_code(&first).is_some()));

    front_end(&fx, FrontEnd::Structured);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    assert!(fx.runner().pty_id("h1").is_none());
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 1, "no second PTY");

    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    assert_eq!(state.stops(0), 1);
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 1);
}

#[test]
fn a_shell_launch_on_a_structured_record_changes_nothing() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| {
            h.launch = Some(LaunchMode::Shell { argv: shell_cmd() });
        })
        .unwrap();
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    assert_eq!(state.stops(0), 0);
    assert_eq!(fx.runner().spawned_argv().len(), 0);
    // A view's ensure is refused too, and writes nothing.
    let req = EnsureRequest {
        room_id: "r1".to_owned(),
        harness_id: "h1".to_owned(),
        rows: 24,
        cols: 80,
        env_profile: None,
        restart: false,
        expect_cmd: None,
        expect_launch: None,
        initiator: skein_proto::harness_started::StartInitiator::View,
    };
    let err = fx.runner().ensure_running(&req, None).err().unwrap();
    assert_eq!(err.code(), "structured");
    assert_eq!(state.starts(), 1);
    assert_eq!(fx.runner().spawned_argv().len(), 0);
}

#[test]
fn the_delivery_port_reaches_the_session() {
    let (fx, state) = structured_fixture();
    let port: &dyn StructuredPort = &**fx.runner();
    assert!(!port.live("h1"));
    assert!(!port.send_prompt("h1", "early", Vec::new()));
    fx.runner().reconcile_now();
    assert!(port.live("h1"));
    assert!(port.send_prompt("h1", "hello\nthere", Vec::new()));
    assert_eq!(*state.handle(0).prompts.lock(), ["hello\nthere"]);
    fx.runner().stop_harness("h1");
    assert!(!port.live("h1"));
    assert!(!port.send_prompt("h1", "late", Vec::new()));
    assert_eq!(state.handle(0).prompts.lock().len(), 1);
}

#[test]
fn start_failed_from_a_client_is_dropped_for_a_structured_record_only() {
    let (fx, _state) = structured_fixture();
    fx.runner()
        .client_phase_input("h1", None, ClientPhaseInput::StartFailed);
    assert_eq!(phase(&fx), None, "structured: dropped");

    front_end(&fx, FrontEnd::Pty);
    fx.runner()
        .client_phase_input("h1", None, ClientPhaseInput::StartFailed);
    assert_eq!(phase(&fx), Some(ActivityPhase::Exited), "pty: honoured");
}

#[test]
fn permission_events_reach_the_sink_and_answers_reach_the_session() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    fx.runner().reconcile_now();
    let events = state.events(0);
    events.permission_requested(PendingPermission {
        request_id: json!(7),
        tool_call_id: "tc1".to_owned(),
        title: None,
        tool_name: None,
        parent_tool_use_id: None,
        options: Vec::new(),
    });
    events.permission_cancelled(&json!(7));
    assert_eq!(*sink.0.lock(), ["requested h1 tc1", "cancelled h1 7"]);

    fx.runner()
        .structured_answer(
            "h1",
            &json!(8),
            &PermissionOutcome::Selected("allow".into()),
        )
        .unwrap();
    assert_eq!(
        *state.handle(0).answers.lock(),
        [(json!(8), PermissionOutcome::Selected("allow".into()))]
    );
    fx.runner().structured_cancel_turn("h1").unwrap();
    assert_eq!(state.handle(0).cancels.load(Ordering::SeqCst), 1);
    assert!(
        fx.runner()
            .structured_answer("ghost", &json!(1), &PermissionOutcome::Cancelled)
            .is_err()
    );
    assert!(fx.runner().structured_cancel_turn("ghost").is_err());
}
