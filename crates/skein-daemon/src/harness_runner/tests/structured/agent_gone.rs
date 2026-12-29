//! What the runner does with a session that ended because its agent is gone
//! (#1150), and with the turns any end finds open. Over the parent module's
//! fake launcher; the classifying and the ending itself are below it, in
//! `structured/agent_gone_tests.rs`.

use skein_proto::harness_update::ConfigOption;

use super::options::{calls, list, map, notices, pick, save, saved, script, sets};
use super::stream::{PromptFailsLauncher, Seen, labels, watch};
use super::*;
use crate::acp::ElicitationOutcome;
use crate::harness_runner::SetConfigError;

const AGENT_GONE: SessionEnd = SessionEnd {
    exit_code: None,
    reason: EndReason::AgentGone,
};

fn gone_error() -> AcpError {
    AcpError::Rpc {
        code: -32603,
        message: "Internal error: The Claude Agent process exited unexpectedly.".to_owned(),
    }
}

#[test]
fn an_agent_gone_end_reads_as_exited_and_is_reported_once() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    // As the real session reports it: the prompt's end, then its own.
    let events = state.events(0);
    events.prompt_finished(1, Err(gone_error()));
    events.ended(AGENT_GONE);
    events.ended(AGENT_GONE);

    let expected = ["started adapter-1", "turn error", "ended exited"];
    assert_eq!(labels(&seen), expected);
    assert_eq!(phase(&fx), Some(ActivityPhase::Exited));
    assert!(!fx.runner().structured_live("h1"));
    assert!(fx.runner().structured_info("h1").unwrap().ended.is_some());
    assert_eq!(*sink.0.lock(), ["ended h1"]);
    // The adapter, still running, is stopped; nothing starts in its place.
    assert!(wait_until(|| state.stops(0) == 1));
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    assert!(fx.runner().stop_harness("h1"));
    assert_eq!(labels(&seen), expected);
}

#[test]
fn an_agent_gone_end_after_a_stop_is_a_no_op() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    assert!(fx.runner().stop_harness("h1"));

    state.events(0).ended(AGENT_GONE);
    assert_eq!(labels(&seen), ["started adapter-1", "ended stopped"]);
    assert_eq!(phase(&fx), None);
    assert_eq!(*sink.0.lock(), ["ended h1"]);
}

#[test]
fn an_old_sessions_agent_gone_end_leaves_its_replacement_alone() {
    let (fx, state) = structured_fixture();
    let sink = Arc::new(Sink::default());
    fx.runner().set_structured_permission_sink(sink.clone());
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    restart(&fx);
    fx.runner().reconcile_now();
    let before = labels(&seen);
    let told = sink.0.lock().clone();

    state.events(0).ended(AGENT_GONE);
    assert_eq!(labels(&seen), before);
    assert!(before.contains(&"ended stopped".to_owned()), "{before:?}");
    assert!(!before.contains(&"ended exited".to_owned()), "{before:?}");
    assert_eq!(*sink.0.lock(), told);
    assert!(fx.runner().structured_live("h1"));
    assert_ne!(phase(&fx), Some(ActivityPhase::Exited));
}

#[test]
fn a_saved_option_whose_re_apply_finds_the_agent_gone_is_kept() {
    let resource_not_found = AcpError::Rpc {
        code: -32002,
        message: "Resource not found".to_owned(),
    };
    for error in [gone_error(), resource_not_found] {
        let (fx, state) = structured_fixture();
        *state.config.lock() = list("opus", "low");
        // Like the real session, the handle ends itself before it answers.
        let ending = Arc::clone(&state);
        let answer = error.clone();
        script(&fx, &state, move |_, _| {
            ending.events(0).ended(AGENT_GONE);
            Err(answer.clone())
        });
        save(&fx, &[("model", "haiku"), ("effort", "high")]);
        let seen = watch(&fx);
        fx.runner().reconcile_now();

        assert_eq!(sets(&state, 0), calls(&[("model", "haiku")]), "{error}");
        assert_eq!(
            saved(&fx),
            map(&[("model", "haiku"), ("effort", "high")]),
            "{error}"
        );
        assert!(notices(&seen).is_empty(), "{error}");
        assert!(!fx.runner().structured_live("h1"));
        assert_eq!(phase(&fx), Some(ActivityPhase::Exited));
        assert_eq!(
            labels(&seen).last().map(String::as_str),
            Some("ended exited")
        );
    }
}

/// A started session with a watcher and these prompts in flight.
fn prompting(prompts: &[&str]) -> (Fx, Arc<FakeState>, Seen) {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    for text in prompts {
        assert!(send(&fx, text));
    }
    (fx, state, seen)
}

fn send(fx: &Fx, text: &str) -> bool {
    StructuredPort::send_prompt(&**fx.runner(), "h1", text, Vec::new())
}

#[test]
fn an_agent_gone_end_closes_the_turn_in_flight_before_it_ends() {
    let late: [Result<String, AcpError>; 2] = [Err(gone_error()), Ok("end_turn".to_owned())];
    for result in late {
        let (_fx, state, seen) = prompting(&["fix it"]);
        state.events(0).ended(AGENT_GONE);
        let expected = [
            "started adapter-1",
            "user fix it",
            "turn error",
            "ended exited",
        ];
        assert_eq!(labels(&seen), expected);

        state.events(0).prompt_finished(1, result);
        assert_eq!(labels(&seen), expected);
    }
}

#[test]
fn an_agent_gone_end_closes_every_turn_in_flight() {
    let (_fx, state, seen) = prompting(&["one", "two"]);
    state.events(0).ended(AGENT_GONE);
    state.events(0).prompt_finished(1, Err(gone_error()));
    state.events(0).prompt_finished(2, Err(gone_error()));
    assert_eq!(
        labels(&seen),
        [
            "started adapter-1",
            "user one",
            "user two",
            "turn error",
            "turn error",
            "ended exited",
        ]
    );
}

#[test]
fn an_agent_gone_end_with_no_prompt_publishes_only_the_end() {
    let (_fx, state, seen) = prompting(&[]);
    state.events(0).ended(AGENT_GONE);
    assert_eq!(labels(&seen), ["started adapter-1", "ended exited"]);
}

#[test]
fn a_finished_turn_is_not_closed_again_by_an_agent_gone_end() {
    let (_fx, state, seen) = prompting(&["one"]);
    state
        .events(0)
        .prompt_finished(1, Ok("end_turn".to_owned()));
    state.events(0).ended(AGENT_GONE);
    assert_eq!(
        labels(&seen),
        [
            "started adapter-1",
            "user one",
            "turn end_turn",
            "ended exited",
        ]
    );

    // With a second prompt still open, only that one is closed.
    let (fx, state, seen) = prompting(&["one"]);
    state
        .events(0)
        .prompt_finished(1, Ok("end_turn".to_owned()));
    assert!(send(&fx, "two"));
    state.events(0).ended(AGENT_GONE);
    assert_eq!(
        labels(&seen),
        [
            "started adapter-1",
            "user one",
            "turn end_turn",
            "user two",
            "turn error",
            "ended exited",
        ]
    );
}

/// Every end that is not a stop closes the open turns before it, and a
/// prompt's result that comes after it adds nothing.
#[test]
fn another_end_closes_every_turn_in_flight_before_it_ends() {
    for (reason, label) in [
        (EndReason::Exited, "ended exited"),
        (EndReason::Disconnected, "ended disconnected"),
    ] {
        for prompts in [&["one"][..], &["one", "two"]] {
            let (_fx, state, seen) = prompting(prompts);
            state.events(0).ended(SessionEnd {
                exit_code: None,
                reason,
            });
            let mut expected = vec!["started adapter-1".to_owned()];
            expected.extend(prompts.iter().map(|p| format!("user {p}")));
            expected.extend(prompts.iter().map(|_| "turn error".to_owned()));
            expected.push(label.to_owned());
            assert_eq!(labels(&seen), expected);

            state.events(0).prompt_finished(1, Err(AcpError::Closed));
            state
                .events(0)
                .prompt_finished(2, Ok("end_turn".to_owned()));
            assert_eq!(labels(&seen), expected);
        }

        let (_fx, state, seen) = prompting(&[]);
        state.events(0).ended(SessionEnd {
            exit_code: None,
            reason,
        });
        assert_eq!(labels(&seen), ["started adapter-1", label]);
    }
}

#[test]
fn a_stop_with_a_prompt_in_flight_publishes_only_the_end() {
    let late: [Result<String, AcpError>; 2] = [Err(AcpError::Closed), Ok("end_turn".to_owned())];
    for result in late {
        let (fx, state, seen) = prompting(&["fix it"]);
        assert!(fx.runner().stop_harness("h1"));
        let expected = ["started adapter-1", "user fix it", "ended stopped"];
        assert_eq!(labels(&seen), expected);

        state.events(0).prompt_finished(1, result);
        assert_eq!(labels(&seen), expected);
    }
}

/// The other order of that race: the prompt's result is reported first.
#[test]
fn a_result_before_another_end_gives_one_turn_end_then_the_end() {
    for (reason, label) in [
        (EndReason::Exited, "ended exited"),
        (EndReason::Disconnected, "ended disconnected"),
    ] {
        let (_fx, state, seen) = prompting(&["fix it"]);
        let end = SessionEnd {
            exit_code: None,
            reason,
        };
        state.events(0).prompt_finished(1, Err(AcpError::Closed));
        state.events(0).ended(end);
        let expected = ["started adapter-1", "user fix it", "turn error", label];
        assert_eq!(labels(&seen), expected);

        state.events(0).prompt_finished(1, Err(AcpError::Closed));
        state.events(0).ended(end);
        assert_eq!(labels(&seen), expected);
    }
}

#[test]
fn a_prompt_that_fails_to_send_leaves_no_turn_open() {
    let (fx, state) = structured_fixture();
    fx.runner()
        .set_structured_launcher(Arc::new(PromptFailsLauncher(FakeLauncher(Arc::clone(
            &state,
        )))));
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    assert!(!send(&fx, "hello"));
    state.events(0).ended(AGENT_GONE);
    assert_eq!(
        labels(&seen),
        [
            "started adapter-1",
            "user hello",
            "turn error",
            "ended exited",
        ]
    );
}

#[test]
fn a_send_that_fails_after_a_stop_publishes_no_turn_end() {
    let (fx, state, seen) = prompting(&[]);
    let (started, in_send) = std::sync::mpsc::channel();
    let (release, hold) = std::sync::mpsc::channel();
    *state.handle(0).prompt_gate.lock() = Some((started, hold));
    let runner = Arc::clone(fx.runner());
    let sender = std::thread::spawn(move || {
        StructuredPort::send_prompt(&*runner, "h1", "hello", Vec::new())
    });
    in_send
        .recv_timeout(Duration::from_secs(5))
        .expect("sending");

    // Stops the session the prompt is being sent to and starts the next one.
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    let before = labels(&seen);
    assert!(before.contains(&"ended stopped".to_owned()), "{before:?}");

    release.send(()).unwrap();
    assert!(!sender.join().unwrap());
    assert_eq!(labels(&seen), before);
}

#[test]
fn a_prompt_after_an_agent_gone_end_is_refused_and_publishes_nothing() {
    let (fx, state, seen) = prompting(&[]);
    state.events(0).ended(AGENT_GONE);
    assert!(!send(&fx, "late"));
    assert_eq!(labels(&seen), ["started adapter-1", "ended exited"]);
    assert!(state.handle(0).prompts.lock().is_empty());
}

/// Where a [`Dying`] handle reports that its agent is gone.
#[derive(Clone, Copy, PartialEq)]
enum DiesIn {
    /// Inside the runner's liveness check, which still answers live.
    LiveCheck,
    /// Inside a prompt's send, which then fails.
    Send,
}

/// The fake's handle, ending its session from within one call once armed.
struct Dying {
    inner: Box<dyn StructuredHandle>,
    events: Arc<dyn SessionEvents>,
    at: DiesIn,
    armed: Arc<AtomicBool>,
}

impl Dying {
    fn die(&self, at: DiesIn) -> bool {
        let now = self.at == at && self.armed.swap(false, Ordering::SeqCst);
        if now {
            self.events.ended(AGENT_GONE);
        }
        now
    }
}

impl StructuredHandle for Dying {
    fn session_id(&self) -> String {
        self.inner.session_id()
    }
    fn is_live(&self) -> bool {
        let live = self.inner.is_live();
        self.die(DiesIn::LiveCheck);
        live
    }
    fn send_prompt(
        &self,
        text: &str,
        images: Vec<skein_proto::request::PromptImage>,
    ) -> Result<u64, AcpError> {
        let id = self.inner.send_prompt(text, images)?;
        if self.die(DiesIn::Send) {
            return Err(gone_error());
        }
        Ok(id)
    }
    fn answer_permission(&self, id: &Value, outcome: &PermissionOutcome) -> Result<(), AcpError> {
        self.inner.answer_permission(id, outcome)
    }
    fn answer_elicitation(&self, id: &Value, outcome: &ElicitationOutcome) -> Result<(), AcpError> {
        self.inner.answer_elicitation(id, outcome)
    }
    fn cancel_turn(&self) -> Result<(), AcpError> {
        self.inner.cancel_turn()
    }
    fn set_config_option(&self, id: &str, v: &str) -> Result<Option<Vec<ConfigOption>>, AcpError> {
        self.inner.set_config_option(id, v)
    }
    fn stop(&self) {
        self.inner.stop();
    }
}

struct DyingLauncher(FakeLauncher, DiesIn, Arc<AtomicBool>);

impl StructuredLauncher for DyingLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        self.0.resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        Ok(Box::new(Dying {
            inner: self.0.start(spec, Arc::clone(&events))?,
            events,
            at: self.1,
            armed: Arc::clone(&self.2),
        }))
    }
}

/// A started session that will end itself `at`, on the next such call.
fn dying(at: DiesIn) -> (Fx, Arc<FakeState>, Seen) {
    let (fx, state) = structured_fixture();
    let armed = Arc::new(AtomicBool::new(false));
    fx.runner().set_structured_launcher(Arc::new(DyingLauncher(
        FakeLauncher(Arc::clone(&state)),
        at,
        Arc::clone(&armed),
    )));
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    armed.store(true, Ordering::SeqCst);
    (fx, state, seen)
}

#[test]
fn a_send_that_fails_after_the_end_closed_its_turn_adds_no_second_one() {
    let (fx, _state, seen) = dying(DiesIn::Send);
    assert!(!send(&fx, "hello"));
    assert_eq!(
        labels(&seen),
        [
            "started adapter-1",
            "user hello",
            "turn error",
            "ended exited",
        ]
    );
}

#[test]
fn a_prompt_that_loses_the_race_with_the_end_publishes_nothing() {
    let (fx, state, seen) = dying(DiesIn::LiveCheck);
    assert!(!send(&fx, "hello"));
    assert_eq!(labels(&seen), ["started adapter-1", "ended exited"]);
    assert!(state.handle(0).prompts.lock().is_empty());
}

#[test]
fn a_pick_that_finds_the_agent_gone_reads_as_no_session_and_keeps_the_saved_options() {
    const MARKER: &str = "adapter-text-marker";
    let errors = [
        (-32603, format!("The process exited unexpectedly. {MARKER}")),
        (-32603, format!("The session has ended. {MARKER}")),
        (-32002, format!("Resource not found {MARKER}")),
    ];
    for (code, message) in errors {
        // The real session ends itself before it answers; an answer that
        // gets there first reads the same.
        for ends_first in [true, false] {
            let (fx, state) = structured_fixture();
            *state.config.lock() = list("opus", "low");
            let ending = Arc::clone(&state);
            let error = AcpError::Rpc {
                code,
                message: message.clone(),
            };
            script(&fx, &state, move |_, _| {
                if ends_first {
                    ending.events(0).ended(AGENT_GONE);
                }
                Err(error.clone())
            });
            fx.runner().reconcile_now();
            save(&fx, &[("effort", "high")]);
            let seen = watch(&fx);

            let answer = pick(&fx, "model", "haiku");
            assert_eq!(answer, Err(SetConfigError::NoSession), "{message}");
            assert!(!format!("{answer:?}").contains(MARKER), "{answer:?}");
            assert_eq!(saved(&fx), map(&[("effort", "high")]), "{message}");
            assert!(notices(&seen).is_empty(), "{message}");
        }
    }
}

#[test]
fn a_pick_that_finds_the_agent_gone_mid_turn_closes_the_turn_first() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    let ending = Arc::clone(&state);
    script(&fx, &state, move |_, _| {
        ending.events(0).ended(AGENT_GONE);
        Err(gone_error())
    });
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let before = labels(&seen).len();
    assert!(send(&fx, "fix it"));

    assert_eq!(pick(&fx, "model", "haiku"), Err(SetConfigError::NoSession));
    assert_eq!(
        labels(&seen)[before..],
        ["user fix it", "turn error", "ended exited"]
    );
}

#[test]
fn a_pick_refused_with_another_rpc_error_keeps_the_adapters_message() {
    for code in [-32603, -32602] {
        let (fx, state) = structured_fixture();
        *state.config.lock() = list("opus", "low");
        script(&fx, &state, move |_, _| {
            Err(AcpError::Rpc {
                code,
                message: "adapter-text-marker".to_owned(),
            })
        });
        fx.runner().reconcile_now();
        assert_eq!(
            pick(&fx, "model", "haiku"),
            Err(SetConfigError::Rejected("adapter-text-marker".to_owned()))
        );
        assert!(fx.runner().structured_live("h1"));
    }
}
