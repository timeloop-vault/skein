//! The saved session options (#963) through the runner: what a confirmed pick
//! writes to the record, and what a session start sets again. Over the parent
//! module's fake launcher, with a script deciding what the adapter answers.

use std::collections::BTreeMap;

use skein_proto::harness_update::{ConfigOption, ConfigOptionValue, HarnessUpdate};
use skein_proto::structured::StructuredStreamItem;

use super::stream::{Seen, watch};
use super::*;
use crate::acp::ElicitationOutcome;
use crate::harness_runner::SetConfigError;
use crate::room_store::RoomStore;
use crate::structured::stream::OPTION_DROPPED_TAG;

pub(super) type Answer = Result<Option<Vec<ConfigOption>>, AcpError>;
type Script = Arc<dyn Fn(&str, &str) -> Answer + Send + Sync>;

/// The fake's handle, with `set_config_option` answered by the script.
struct Scripted(Box<dyn StructuredHandle>, Script);

impl StructuredHandle for Scripted {
    fn set_config_option(&self, id: &str, value: &str) -> Answer {
        // The inner fake records the call.
        self.0.set_config_option(id, value)?;
        (self.1)(id, value)
    }
    fn initial_config_options(&self) -> Vec<ConfigOption> {
        self.0.initial_config_options()
    }
    fn session_id(&self) -> String {
        self.0.session_id()
    }
    fn is_live(&self) -> bool {
        self.0.is_live()
    }
    fn send_prompt(
        &self,
        text: &str,
        images: Vec<skein_proto::request::PromptImage>,
    ) -> Result<u64, AcpError> {
        self.0.send_prompt(text, images)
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
    fn stop(&self) {
        self.0.stop();
    }
}

struct ScriptedLauncher(FakeLauncher, Script);

impl StructuredLauncher for ScriptedLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        self.0.resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        Ok(Box::new(Scripted(
            self.0.start(spec, events)?,
            Arc::clone(&self.1),
        )))
    }
}

pub(super) fn script(
    fx: &Fx,
    state: &Arc<FakeState>,
    f: impl Fn(&str, &str) -> Answer + Send + Sync + 'static,
) {
    fx.runner()
        .set_structured_launcher(Arc::new(ScriptedLauncher(
            FakeLauncher(Arc::clone(state)),
            Arc::new(f),
        )));
}

fn option(id: &str, current: &str, values: &[&str]) -> ConfigOption {
    ConfigOption {
        id: id.to_owned(),
        name: id.to_owned(),
        description: None,
        category: None,
        current_value: current.to_owned(),
        options: values
            .iter()
            .map(|v| ConfigOptionValue {
                value: (*v).to_owned(),
                name: (*v).to_owned(),
                description: None,
            })
            .collect(),
    }
}

/// The adapter's list with these current values.
pub(super) fn list(model: &str, effort: &str) -> Vec<ConfigOption> {
    vec![
        option("mode", "default", &["default", "plan"]),
        option("model", model, &["opus", "haiku", "sonnet"]),
        option("effort", effort, &["low", "high"]),
        option("ultracode", "off", &["off", "on"]),
    ]
}

/// An adapter that accepts what it is asked and lists the result.
pub(super) fn accepting(fx: &Fx, state: &Arc<FakeState>) {
    *state.config.lock() = list("opus", "low");
    let current = Mutex::new(("opus".to_owned(), "low".to_owned()));
    script(fx, state, move |id, value| {
        let mut current = current.lock();
        match id {
            "model" => value.clone_into(&mut current.0),
            "effort" => value.clone_into(&mut current.1),
            _ => {}
        }
        Ok(Some(list(&current.0, &current.1)))
    });
}

pub(super) fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

pub(super) fn save(fx: &Fx, pairs: &[(&str, &str)]) {
    let options = map(pairs);
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| h.session_options = options)
        .unwrap();
}

pub(super) fn saved(fx: &Fx) -> BTreeMap<String, String> {
    stored(fx).session_options
}

pub(super) fn pick(fx: &Fx, id: &str, value: &str) -> Result<(), SetConfigError> {
    fx.runner().structured_set_config_option("h1", id, value)
}

pub(super) fn sets(state: &FakeState, i: usize) -> Vec<(String, String)> {
    state.handle(i).config_sets.lock().clone()
}

pub(super) fn calls(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

pub(super) fn updates(seen: &Seen) -> Vec<HarnessUpdate> {
    seen.lock()
        .iter()
        .filter_map(|i| match i {
            StructuredStreamItem::Update { update, .. } => Some(update.clone()),
            _ => None,
        })
        .collect()
}

/// The raw payload of every drop notice.
pub(super) fn notices(seen: &Seen) -> Vec<Value> {
    updates(seen)
        .into_iter()
        .filter_map(|u| match u {
            HarnessUpdate::Unknown { tag, raw } if tag == OPTION_DROPPED_TAG => Some(raw),
            _ => None,
        })
        .collect()
}

/// The logged `(model, effort)` of the first option snapshot.
fn first_snapshot(seen: &Seen) -> (String, String) {
    let first = updates(seen).into_iter().next().expect("an update");
    let HarnessUpdate::ConfigOptionUpdate { config_options } = first else {
        panic!("not a snapshot: {first:?}");
    };
    let of = |id: &str| {
        config_options
            .iter()
            .find(|o| o.id == id)
            .unwrap()
            .current_value
            .clone()
    };
    (of("model"), of("effort"))
}

#[test]
fn a_pick_is_saved_and_a_pick_of_the_start_default_clears_it() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();

    pick(&fx, "model", "haiku").unwrap();
    assert_eq!(saved(&fx), map(&[("model", "haiku")]));
    pick(&fx, "effort", "high").unwrap();
    assert_eq!(saved(&fx), map(&[("model", "haiku"), ("effort", "high")]));
    pick(&fx, "model", "opus").unwrap();
    assert_eq!(saved(&fx), map(&[("effort", "high")]));
}

#[test]
fn the_adapters_confirmed_value_is_saved_not_the_requested_one() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    script(&fx, &state, |_, _| Ok(Some(list("sonnet", "low"))));
    fx.runner().reconcile_now();

    pick(&fx, "model", "haiku").unwrap();
    assert_eq!(saved(&fx), map(&[("model", "sonnet")]));
}

#[test]
fn mode_and_ultracode_picks_and_empty_replies_save_nothing() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();
    pick(&fx, "mode", "plan").unwrap();
    pick(&fx, "ultracode", "on").unwrap();
    assert!(saved(&fx).is_empty());
    assert_eq!(pick(&fx, "agent", "x"), Err(SetConfigError::Owned));
    assert!(saved(&fx).is_empty());

    for reply in [Ok(Some(Vec::new())), Ok(None)] {
        let (fx, state) = structured_fixture();
        *state.config.lock() = list("opus", "low");
        script(&fx, &state, move |_, _| reply.clone());
        fx.runner().reconcile_now();
        pick(&fx, "model", "haiku").unwrap();
        assert!(saved(&fx).is_empty());
    }
}

#[test]
fn a_refused_pick_saves_nothing() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    script(&fx, &state, |_, _| {
        Err(AcpError::Rpc {
            code: -32602,
            message: "no".to_owned(),
        })
    });
    fx.runner().reconcile_now();
    save(&fx, &[("effort", "high")]);

    assert!(matches!(
        pick(&fx, "model", "haiku"),
        Err(SetConfigError::Rejected(_))
    ));
    assert_eq!(saved(&fx), map(&[("effort", "high")]));
}

#[test]
fn a_reply_that_lands_after_a_restart_saves_nothing() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    fx.runner().reconcile_now();
    let (started_tx, started_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let old = state.handle(0);
    *old.config_gate.lock() = Some((started_tx, release_rx));
    *old.config_reply.lock() = Some(Ok(Some(list("haiku", "low"))));

    let runner = Arc::clone(fx.runner());
    let call =
        std::thread::spawn(move || runner.structured_set_config_option("h1", "model", "haiku"));
    started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    release_tx.send(()).unwrap();

    assert_eq!(call.join().unwrap(), Err(SetConfigError::NoSession));
    assert!(saved(&fx).is_empty());
}

#[test]
fn a_restart_sets_model_then_effort_before_the_first_snapshot() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();
    pick(&fx, "effort", "high").unwrap();
    pick(&fx, "model", "haiku").unwrap();

    accepting(&fx, &state);
    restart(&fx);
    fx.runner().reconcile_now();

    assert_eq!(state.starts(), 2);
    assert_eq!(
        sets(&state, 1),
        calls(&[("model", "haiku"), ("effort", "high")])
    );
    let seen = watch(&fx);
    assert_eq!(first_snapshot(&seen), ("haiku".into(), "high".into()));
    assert_eq!(notices(&seen).len(), 0);
    assert_eq!(saved(&fx), map(&[("model", "haiku"), ("effort", "high")]));

    // The start default is what the start listed, before the re-apply.
    pick(&fx, "model", "opus").unwrap();
    assert_eq!(saved(&fx), map(&[("effort", "high")]));
}

#[test]
fn a_new_conversation_in_place_of_a_missing_one_gets_the_saved_options() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| {
            h.session_id = Some("gone".to_owned());
        })
        .unwrap();
    save(&fx, &[("model", "haiku")]);
    fx.runner().reconcile_now();

    assert_eq!(state.attempts.lock()[0].resume, None);
    assert_eq!(sets(&state, 0), calls(&[("model", "haiku")]));
    assert_eq!(saved(&fx), map(&[("model", "haiku")]));
}

#[test]
fn a_cold_daemon_over_a_stored_record_sets_the_saved_options() {
    let (fx, _) = structured_fixture();
    save(&fx, &[("model", "haiku"), ("effort", "high")]);
    fx.daemon.rooms.flush().unwrap();

    let fx = fx.restarted();
    let state = Arc::new(FakeState::default());
    accepting(&fx, &state);
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.runner()
        .set_folder_trust(Arc::new(|_, _| FolderTrust::Trusted));
    crate::rooms::load_rooms(&fx.daemon.db, &fx.daemon.rooms).unwrap();
    fx.runner().reconcile_now();

    assert_eq!(state.starts(), 1);
    assert_eq!(
        sets(&state, 0),
        calls(&[("model", "haiku"), ("effort", "high")])
    );
}

#[test]
fn a_record_with_no_saved_options_or_only_the_current_ones_sends_nothing() {
    for pairs in [&[][..], &[("model", "opus"), ("effort", "low")][..]] {
        let (fx, state) = structured_fixture();
        accepting(&fx, &state);
        save(&fx, pairs);
        fx.runner().reconcile_now();
        assert!(sets(&state, 0).is_empty(), "{pairs:?}");
        assert_eq!(saved(&fx), map(pairs));
    }
}

#[test]
fn mode_on_a_record_is_never_set_again() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    save(&fx, &[("mode", "plan"), ("ultracode", "on")]);
    fx.runner().reconcile_now();
    assert_eq!(sets(&state, 0).len(), 0);
}

#[test]
fn a_value_no_longer_offered_is_removed_and_noticed_after_the_snapshot() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    save(&fx, &[("model", "gone"), ("effort", "high")]);
    fx.runner().reconcile_now();

    assert_eq!(sets(&state, 0), calls(&[("effort", "high")]));
    assert_eq!(saved(&fx), map(&[("effort", "high")]));
    assert!(fx.runner().structured_live("h1"));
    assert!(fx.runner().structured_start_error("h1").is_none());

    // A late attach replays it: started, snapshot, notice.
    let seen = watch(&fx);
    assert_eq!(first_snapshot(&seen), ("opus".into(), "high".into()));
    let all = updates(&seen);
    assert_eq!(all.len(), 2, "{all:?}");
    assert_eq!(
        notices(&seen),
        [json!({"configId": "model", "value": "gone", "current": "opus"})]
    );

    // The next start has nothing to drop, and the log starts over.
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    assert_eq!(notices(&watch(&fx)).len(), 0);
}

#[test]
fn a_saved_option_the_session_does_not_have_stays_saved_and_unsent() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = vec![option("model", "opus", &["opus"])];
    save(&fx, &[("effort", "high")]);
    fx.runner().reconcile_now();

    assert_eq!(sets(&state, 0).len(), 0);
    assert_eq!(saved(&fx), map(&[("effort", "high")]));
    assert_eq!(notices(&watch(&fx)).len(), 0);
}

#[test]
fn a_refusal_at_start_drops_the_value_and_the_session_still_runs() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    script(&fx, &state, |_, _| {
        Err(AcpError::Rpc {
            code: -32602,
            message: "no".to_owned(),
        })
    });
    save(&fx, &[("model", "haiku")]);
    fx.runner().reconcile_now();

    assert_eq!(sets(&state, 0), calls(&[("model", "haiku")]));
    assert!(saved(&fx).is_empty());
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(
        notices(&watch(&fx)),
        [json!({"configId": "model", "value": "haiku", "current": "opus"})]
    );
}

#[test]
fn a_reply_on_another_value_at_start_drops_the_saved_one() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    script(&fx, &state, |_, _| Ok(Some(list("sonnet", "low"))));
    save(&fx, &[("model", "haiku")]);
    fx.runner().reconcile_now();

    assert!(saved(&fx).is_empty());
    assert_eq!(
        notices(&watch(&fx)),
        [json!({"configId": "model", "value": "haiku", "current": "sonnet"})]
    );
}

#[test]
fn a_call_without_an_answer_keeps_the_value_and_says_nothing() {
    for error in [AcpError::Timeout, AcpError::Closed] {
        let (fx, state) = structured_fixture();
        *state.config.lock() = list("opus", "low");
        let answer = error.clone();
        script(&fx, &state, move |_, _| Err(answer.clone()));
        save(&fx, &[("model", "haiku")]);
        fx.runner().reconcile_now();

        assert_eq!(saved(&fx), map(&[("model", "haiku")]), "{error}");
        assert!(fx.runner().structured_live("h1"));
        assert!(fx.runner().structured_start_error("h1").is_none());
        assert_eq!(notices(&watch(&fx)).len(), 0);
    }
}

#[test]
fn an_unanswered_model_call_ends_the_re_apply() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    script(&fx, &state, |_, _| Err(AcpError::Timeout));
    // `max` is not in this list; the saved model's list might offer it.
    save(&fx, &[("model", "haiku"), ("effort", "max")]);
    fx.runner().reconcile_now();

    assert_eq!(sets(&state, 0), calls(&[("model", "haiku")]));
    assert_eq!(saved(&fx), map(&[("model", "haiku"), ("effort", "max")]));
    assert!(fx.runner().structured_live("h1"));
    assert_eq!(notices(&watch(&fx)).len(), 0);
}

/// Saves a model on the record while the adapter is starting.
struct SavingLauncher(ScriptedLauncher, Arc<RoomStore>);

impl StructuredLauncher for SavingLauncher {
    fn resolve(&self, s: &SpawnSettings, e: &[(OsString, OsString)]) -> Result<Programs, String> {
        self.0.resolve(s, e)
    }
    fn start(
        &self,
        spec: &SessionSpec,
        events: Arc<dyn SessionEvents>,
    ) -> Result<Box<dyn StructuredHandle>, SessionError> {
        let handle = self.0.start(spec, events)?;
        self.1
            .edit_harness("test", "r1", "h1", |h| {
                h.session_options = map(&[("model", "sonnet")]);
            })
            .unwrap();
        Ok(handle)
    }
}

#[test]
fn a_value_saved_while_the_adapter_started_is_the_one_set() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    let accept: Script = Arc::new(|_, value| Ok(Some(list(value, "low"))));
    fx.runner().set_structured_launcher(Arc::new(SavingLauncher(
        ScriptedLauncher(FakeLauncher(Arc::clone(&state)), accept),
        Arc::clone(&fx.daemon.rooms),
    )));
    save(&fx, &[("model", "haiku")]);
    fx.runner().reconcile_now();

    assert_eq!(sets(&state, 0), calls(&[("model", "sonnet")]));
    assert_eq!(saved(&fx), map(&[("model", "sonnet")]));
}

#[test]
fn a_value_saved_while_the_start_ran_survives_the_drop() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    let rooms = Arc::clone(&fx.daemon.rooms);
    script(&fx, &state, move |_, _| {
        rooms
            .edit_harness("test", "r1", "h1", |h| {
                h.session_options
                    .insert("model".to_owned(), "sonnet".to_owned());
            })
            .unwrap();
        Err(AcpError::Rpc {
            code: -32602,
            message: "no".to_owned(),
        })
    });
    save(&fx, &[("model", "haiku")]);
    fx.runner().reconcile_now();

    assert_eq!(saved(&fx), map(&[("model", "sonnet")]));
}
