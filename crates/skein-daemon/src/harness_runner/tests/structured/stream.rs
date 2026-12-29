//! What a structured session publishes to the update stream (#938): the
//! runner's own items (`started`, the prompt's user chunk, `ended`) and the
//! hooks' (translated updates, `turn_ended`), in order, once each. Over the
//! parent module's fake launcher.

use skein_proto::harness_update::{ConfigOption, ContentBlock, HarnessUpdate, MessageChunk};
use skein_proto::structured::StructuredStreamItem;

use super::*;
use crate::acp::ElicitationOutcome;
use crate::room_store::RoomStore;
use crate::structured::stream::{HISTORY_BEGIN_TAG, HISTORY_END_TAG, START_FAILED_TAG};

struct Collect(Arc<Mutex<Vec<StructuredStreamItem>>>);

impl StreamSink<StructuredStreamItem> for Collect {
    fn send(&self, item: StructuredStreamItem) -> Result<(), String> {
        self.0.lock().push(item);
        Ok(())
    }
}

pub(super) type Seen = Arc<Mutex<Vec<StructuredStreamItem>>>;

/// A subscriber on the daemon's structured stream, attached before the
/// session starts.
pub(super) fn watch(fx: &Fx) -> Seen {
    let seen = Seen::default();
    let _ = fx
        .daemon
        .structured_stream
        .attach("h1", Box::new(Collect(Arc::clone(&seen))));
    seen
}

fn text_of(chunk: &MessageChunk) -> String {
    match &chunk.content {
        ContentBlock::Text { text } => text.clone(),
        other => format!("{other:?}"),
    }
}

/// One short label per item, `attached` and `live` left out.
pub(super) fn labels(seen: &Seen) -> Vec<String> {
    seen.lock()
        .iter()
        .filter_map(|item| match item {
            StructuredStreamItem::Started { session_id, .. } => {
                Some(format!("started {session_id}"))
            }
            StructuredStreamItem::Ended { reason, .. } => Some(format!("ended {reason}")),
            StructuredStreamItem::Update { update, .. } => Some(match update {
                HarnessUpdate::UserMessageChunk(c) => format!("user {}", text_of(c)),
                HarnessUpdate::AgentMessageChunk(c) => format!("agent {}", text_of(c)),
                HarnessUpdate::TurnEnded { stop_reason } => format!("turn {stop_reason}"),
                other => format!("other {other:?}"),
            }),
            StructuredStreamItem::Attached { .. } | StructuredStreamItem::Live => None,
        })
        .collect()
}

pub(super) fn seqs(seen: &Seen) -> Vec<u64> {
    seen.lock()
        .iter()
        .filter_map(|item| match item {
            StructuredStreamItem::Started { seq, .. }
            | StructuredStreamItem::Update { seq, .. }
            | StructuredStreamItem::Ended { seq, .. } => Some(*seq),
            _ => None,
        })
        .collect()
}

fn agent_chunk(events: &Arc<dyn SessionEvents>, text: &str) {
    events.update(
        "agent_message_chunk",
        &json!({"content": {"type": "text", "text": text}}),
    );
}

/// Fails every prompt write; everything else is the fake's.
struct PromptFails(Box<dyn StructuredHandle>);

impl StructuredHandle for PromptFails {
    fn session_id(&self) -> String {
        self.0.session_id()
    }
    fn is_live(&self) -> bool {
        self.0.is_live()
    }
    fn send_prompt(
        &self,
        _: &str,
        _: Vec<skein_proto::request::PromptImage>,
    ) -> Result<u64, AcpError> {
        Err(AcpError::Closed)
    }
    fn answer_permission(&self, id: &Value, outcome: &PermissionOutcome) -> Result<(), AcpError> {
        self.0.answer_permission(id, outcome)
    }
    fn answer_elicitation(&self, id: &Value, outcome: &ElicitationOutcome) -> Result<(), AcpError> {
        self.0.answer_elicitation(id, outcome)
    }
    fn cancel_turn(&self) -> Result<(), AcpError> {
        self.0.cancel_turn()
    }
    fn set_config_option(&self, id: &str, v: &str) -> Result<Option<Vec<ConfigOption>>, AcpError> {
        self.0.set_config_option(id, v)
    }
    fn stop(&self) {
        self.0.stop();
    }
}

pub(super) struct PromptFailsLauncher(pub(super) FakeLauncher);

impl StructuredLauncher for PromptFailsLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        self.0.resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        Ok(Box::new(PromptFails(self.0.start(spec, events)?)))
    }
}

#[test]
fn a_session_streams_started_prompt_updates_turn_end_and_one_stop() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    assert_eq!(labels(&seen), ["started adapter-1"]);

    let port: &dyn StructuredPort = &**fx.runner();
    assert!(port.send_prompt("h1", "fix it", Vec::new()));
    assert_eq!(state.handle(0).prompts.lock().clone(), ["fix it"]);
    agent_chunk(&state.events(0), "on it");
    state
        .events(0)
        .prompt_finished(1, Ok("end_turn".to_owned()));
    assert_eq!(
        labels(&seen),
        [
            "started adapter-1",
            "user fix it",
            "agent on it",
            "turn end_turn"
        ]
    );

    assert!(fx.runner().stop_harness("h1"));
    assert!(!fx.runner().stop_harness("h1"), "nothing left to stop");
    let all = labels(&seen);
    assert_eq!(all.last().map(String::as_str), Some("ended stopped"));
    assert_eq!(all.iter().filter(|l| l.starts_with("ended")).count(), 1);
    let seqs = seqs(&seen);
    assert_eq!(seqs, [1, 2, 3, 4, 5]);
}

#[test]
fn the_start_reply_config_options_follow_started_as_one_update() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        description: None,
        category: None,
        current_value: "opus".into(),
        options: Vec::new(),
    }];
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let items: Vec<_> = seen
        .lock()
        .iter()
        .filter(|i| {
            !matches!(
                i,
                StructuredStreamItem::Attached { .. } | StructuredStreamItem::Live
            )
        })
        .cloned()
        .collect();
    assert!(matches!(
        items.as_slice(),
        [
            StructuredStreamItem::Started { .. },
            StructuredStreamItem::Update {
                update: HarnessUpdate::ConfigOptionUpdate { config_options },
                ..
            },
        ] if config_options[0].id == "model"
    ));
    assert_eq!(seqs(&seen), [1, 2]);
}

#[test]
fn a_session_that_ends_by_itself_publishes_one_ended_and_a_later_stop_adds_none() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    state.events(0).ended(SessionEnd {
        exit_code: Some(3),
        reason: EndReason::Exited,
    });
    assert_eq!(labels(&seen), ["started adapter-1", "ended exited"]);
    // The adapter's own late reports (a second end, a prompt result) are
    // dropped by the closed hooks.
    state.events(0).ended(SessionEnd {
        exit_code: None,
        reason: EndReason::Disconnected,
    });
    state
        .events(0)
        .prompt_finished(1, Ok("end_turn".to_owned()));
    assert!(fx.runner().stop_harness("h1"));

    let all = labels(&seen);
    assert_eq!(all, ["started adapter-1", "ended exited"]);
}

#[test]
fn a_disconnected_adapter_reads_as_disconnected() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    state.events(0).ended(SessionEnd {
        exit_code: None,
        reason: EndReason::Disconnected,
    });
    assert_eq!(labels(&seen), ["started adapter-1", "ended disconnected"]);
}

#[test]
fn a_prompt_that_fails_to_send_publishes_the_user_chunk_then_an_error_turn() {
    let (fx, state) = structured_fixture();
    fx.runner()
        .set_structured_launcher(Arc::new(PromptFailsLauncher(FakeLauncher(Arc::clone(
            &state,
        )))));
    let seen = watch(&fx);
    fx.runner().reconcile_now();

    let port: &dyn StructuredPort = &**fx.runner();
    assert!(!port.send_prompt("h1", "hello", Vec::new()));
    assert_eq!(
        labels(&seen),
        ["started adapter-1", "user hello", "turn error"]
    );
}

#[test]
fn a_prompt_that_the_agent_fails_ends_the_turn_as_error() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    state.events(0).prompt_finished(4, Err(AcpError::Closed));
    assert_eq!(labels(&seen), ["started adapter-1", "turn error"]);
}

#[test]
fn an_old_session_publishes_nothing_after_its_stop() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let old = state.events(0);
    assert!(fx.runner().stop_harness("h1"));
    let before = labels(&seen);

    agent_chunk(&old, "late");
    old.prompt_finished(1, Ok("end_turn".to_owned()));
    old.ended(SessionEnd {
        exit_code: Some(0),
        reason: EndReason::Exited,
    });
    assert_eq!(labels(&seen), before);
    assert_eq!(before, ["started adapter-1", "ended stopped"]);
}

#[test]
fn a_restart_ends_the_old_session_and_starts_the_next_with_seq_continuing() {
    let (fx, state) = structured_fixture();
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);

    assert_eq!(
        labels(&seen),
        ["started adapter-1", "ended stopped", "started adapter-2"]
    );
    assert_eq!(seqs(&seen), [1, 2, 3]);
}

/// The one label of a start failure, with the sentence the runner kept.
fn failure_label(fx: &Fx) -> String {
    let why = fx.runner().structured_start_error("h1").unwrap();
    format!(
        "other {:?}",
        HarnessUpdate::Unknown {
            tag: START_FAILED_TAG.to_owned(),
            raw: json!({ "message": why }),
        }
    )
}

#[test]
fn a_start_the_adapter_fails_publishes_one_failure_item() {
    let (fx, state) = structured_fixture();
    *state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1);
    assert_eq!(labels(&seen), [failure_label(&fx)]);
    assert_eq!(seqs(&seen), [1]);
}

struct ResolveFails;

impl StructuredLauncher for ResolveFails {
    fn resolve(&self, _: &SpawnSettings, _: &[(OsString, OsString)]) -> Result<Programs, String> {
        Err("no adapter here".to_owned())
    }
    fn start(
        &self,
        _: &SessionSpec,
        _: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        unreachable!("resolve fails first")
    }
}

#[test]
fn a_start_that_fails_to_resolve_publishes_one_failure_item() {
    let (fx, _state) = structured_fixture();
    fx.runner().set_structured_launcher(Arc::new(ResolveFails));
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    assert_eq!(
        fx.runner().structured_start_error("h1").as_deref(),
        Some("no adapter here")
    );
    assert_eq!(labels(&seen), [failure_label(&fx)]);
}

/// Sends updates during `start`, then fails it; keeps the events so a late
/// update can follow.
struct UpdatesThenFail(Arc<FakeState>);

impl StructuredLauncher for UpdatesThenFail {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        FakeLauncher(Arc::clone(&self.0)).resolve(s, e)
    }
    fn start(
        &self,
        _: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        agent_chunk(&events, "replayed");
        self.0.events.lock().push(events);
        Err(SessionError::Adapter(AdapterError::NotFound))
    }
}

#[test]
fn an_update_drained_after_a_failed_start_is_not_logged() {
    let (fx, state) = structured_fixture();
    fx.runner()
        .set_structured_launcher(Arc::new(UpdatesThenFail(Arc::clone(&state))));
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    agent_chunk(&state.events(0), "late");
    assert_eq!(labels(&seen), [failure_label(&fx)]);
    let late = watch(&fx);
    assert_eq!(labels(&late), [failure_label(&fx)]);
}

/// Replays one update of history, marks its end, then sends a live one, all
/// during `start`.
struct ReplaysHistory(FakeLauncher);

impl StructuredLauncher for ReplaysHistory {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        self.0.resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        agent_chunk(&events, "old");
        events.history_replayed();
        agent_chunk(&events, "new");
        self.0.start(spec, events)
    }
}

#[test]
fn the_runner_forwards_the_end_of_the_replayed_history_to_the_stream() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = vec![ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        description: None,
        category: None,
        current_value: "opus".into(),
        options: Vec::new(),
    }];
    fx.runner()
        .set_structured_launcher(Arc::new(ReplaysHistory(FakeLauncher(Arc::clone(&state)))));
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    let all = labels(&seen);
    assert_eq!(all.len(), 6, "{all:?}");
    assert_eq!(all[0], "started adapter-1");
    assert!(all[1].contains("ConfigOptionUpdate"), "{all:?}");
    assert!(all[2].contains(HISTORY_BEGIN_TAG), "{all:?}");
    assert_eq!(all[3], "agent old");
    assert!(all[4].contains(HISTORY_END_TAG), "{all:?}");
    assert_eq!(all[5], "agent new");
}

#[test]
fn each_failed_attempt_publishes_one_item() {
    let (fx, state) = structured_fixture();
    *state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    let seen = watch(&fx);
    fx.runner().reconcile_now();
    fx.runner().reconcile_now();
    assert_eq!(labels(&seen).len(), 1, "not retried, so not repeated");

    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(labels(&seen), [failure_label(&fx), failure_label(&fx)]);
    assert_eq!(seqs(&seen), [1, 2]);
}

/// Archives the room while the start is running, then fails it.
struct ArchiveThenFail(Arc<RoomStore>);

impl StructuredLauncher for ArchiveThenFail {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        FakeLauncher(Arc::default()).resolve(s, e)
    }
    fn start(
        &self,
        _: &SessionSpec,
        _: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        let archive = RoomCommand::ArchiveRoom {
            room_id: "r1".to_owned(),
            closed_by: None,
        };
        self.0.execute("test", vec![archive]).unwrap();
        Err(SessionError::Adapter(AdapterError::NotFound))
    }
}

#[test]
fn a_failure_of_a_harness_removed_during_the_start_leaves_no_stream() {
    let (fx, _state) = structured_fixture();
    fx.runner()
        .set_structured_launcher(Arc::new(ArchiveThenFail(Arc::clone(&fx.daemon.rooms))));
    fx.runner().reconcile_now();
    assert_eq!(fx.daemon.structured_stream.ids(), Vec::<String>::new());
}
