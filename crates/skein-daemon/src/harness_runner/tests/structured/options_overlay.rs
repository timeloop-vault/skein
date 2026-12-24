//! The confirmed values laid over the adapter's own option updates (#963), and
//! one pick at a time per harness. Over `options.rs`'s scripted launcher.

use std::sync::mpsc;

use skein_proto::harness_update::{ConfigOption, HarnessUpdate};

use super::options::{accepting, calls, list, map, pick, save, saved, script, sets, updates};
use super::stream::{Seen, watch};
use super::*;
use crate::harness_runner::SetConfigError;

/// The adapter reports `options` on its own, on the `i`th session.
fn adapter_update(state: &FakeState, i: usize, options: &[ConfigOption]) {
    state.events(i).update(
        "config_option_update",
        &json!({"sessionUpdate": "config_option_update", "configOptions": options}),
    );
}

/// The lists of every published option update, the start snapshot included.
fn lists(seen: &Seen) -> Vec<Vec<ConfigOption>> {
    updates(seen)
        .into_iter()
        .filter_map(|u| match u {
            HarnessUpdate::ConfigOptionUpdate { config_options } => Some(config_options),
            _ => None,
        })
        .collect()
}

fn last_list(seen: &Seen) -> Vec<ConfigOption> {
    lists(seen).pop().expect("an option update")
}

/// The fake's list with the mode moved, so a test sees it pass untouched.
fn planning(model: &str, effort: &str) -> Vec<ConfigOption> {
    let mut options = list(model, effort);
    "plan".clone_into(&mut options[0].current_value);
    options
}

#[test]
fn an_update_with_the_defaults_after_a_resumed_start_shows_the_saved_values() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    save(&fx, &[("model", "haiku"), ("effort", "high")]);
    fx.runner().reconcile_now();
    accepting(&fx, &state);
    restart(&fx);
    fx.runner().reconcile_now();
    let seen = watch(&fx);

    adapter_update(&state, 1, &planning("opus", "low"));

    assert_eq!(lists(&seen).len(), 2);
    assert_eq!(last_list(&seen), planning("haiku", "high"));
}

#[test]
fn an_update_held_by_the_start_is_logged_with_the_saved_values() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    let adapter = Arc::clone(&state);
    script(&fx, &state, move |id, _| {
        if id == "model" {
            adapter_update(&adapter, 0, &planning("opus", "low"));
            Ok(Some(list("haiku", "low")))
        } else {
            Ok(Some(list("haiku", "high")))
        }
    });
    save(&fx, &[("model", "haiku"), ("effort", "high")]);
    fx.runner().reconcile_now();

    assert_eq!(
        lists(&watch(&fx)),
        [list("haiku", "high"), planning("haiku", "high")]
    );
}

#[test]
fn with_nothing_saved_or_picked_an_adapter_update_passes_unchanged() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();
    let seen = watch(&fx);

    adapter_update(&state, 0, &planning("sonnet", "high"));

    assert_eq!(last_list(&seen), planning("sonnet", "high"));
}

#[test]
fn a_picked_value_stays_over_a_later_update_the_start_default_included() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();
    let seen = watch(&fx);

    pick(&fx, "model", "haiku").unwrap();
    adapter_update(&state, 0, &list("opus", "high"));
    // Effort was never picked: it follows the adapter.
    assert_eq!(last_list(&seen), list("haiku", "high"));

    pick(&fx, "model", "opus").unwrap();
    assert!(saved(&fx).is_empty());
    adapter_update(&state, 0, &list("sonnet", "low"));
    assert_eq!(last_list(&seen), list("opus", "low"));
}

#[test]
fn a_pick_without_an_answer_stops_laying_the_confirmed_value_over_updates() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    script(&fx, &state, |_, value| {
        if value == "sonnet" {
            Err(AcpError::Timeout)
        } else {
            Ok(Some(list("haiku", "low")))
        }
    });
    fx.runner().reconcile_now();
    let seen = watch(&fx);

    pick(&fx, "model", "haiku").unwrap();
    assert!(matches!(
        pick(&fx, "model", "sonnet"),
        Err(SetConfigError::Failed(_))
    ));
    adapter_update(&state, 0, &list("sonnet", "low"));

    assert_eq!(last_list(&seen), list("sonnet", "low"));
}

#[test]
fn a_restart_forgets_what_the_previous_session_confirmed() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();
    pick(&fx, "model", "haiku").unwrap();
    pick(&fx, "model", "opus").unwrap();
    assert!(saved(&fx).is_empty());

    accepting(&fx, &state);
    restart(&fx);
    fx.runner().reconcile_now();
    let seen = watch(&fx);
    adapter_update(&state, 1, &list("sonnet", "high"));

    assert_eq!(state.starts(), 2);
    assert_eq!(last_list(&seen), list("sonnet", "high"));
}

#[test]
fn a_value_dropped_at_start_is_not_laid_over_later_updates() {
    let (fx, state) = structured_fixture();
    *state.config.lock() = list("opus", "low");
    // The model is answered with another one; the effort is accepted.
    script(&fx, &state, |id, _| {
        let effort = if id == "effort" { "high" } else { "low" };
        Ok(Some(list("sonnet", effort)))
    });
    save(&fx, &[("model", "haiku"), ("effort", "high")]);
    fx.runner().reconcile_now();
    assert_eq!(saved(&fx), map(&[("effort", "high")]));
    let seen = watch(&fx);

    adapter_update(&state, 0, &list("opus", "low"));

    assert_eq!(last_list(&seen), list("opus", "high"));
}

#[test]
fn a_second_pick_waits_for_the_first_and_record_and_views_agree() {
    let (fx, state) = structured_fixture();
    accepting(&fx, &state);
    fx.runner().reconcile_now();
    let seen = watch(&fx);
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    *state.handle(0).config_gate.lock() = Some((started_tx, release_rx));
    let pick_on_a_thread = |value: &'static str| {
        let runner = Arc::clone(fx.runner());
        std::thread::spawn(move || runner.structured_set_config_option("h1", "model", value))
    };

    let first = pick_on_a_thread("haiku");
    started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let second = pick_on_a_thread("sonnet");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(sets(&state, 0), calls(&[("model", "haiku")]));
    assert!(!second.is_finished());
    release_tx.send(()).unwrap();

    assert_eq!(first.join().unwrap(), Ok(()));
    assert_eq!(second.join().unwrap(), Ok(()));
    assert_eq!(
        sets(&state, 0),
        calls(&[("model", "haiku"), ("model", "sonnet")])
    );
    assert_eq!(saved(&fx), map(&[("model", "sonnet")]));
    assert_eq!(last_list(&seen), list("sonnet", "low"));
}

#[test]
fn a_blocked_pick_holds_up_neither_a_restart_nor_a_stop() {
    for stop in [false, true] {
        let (fx, state) = structured_fixture();
        accepting(&fx, &state);
        fx.runner().reconcile_now();
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        *state.handle(0).config_gate.lock() = Some((started_tx, release_rx));
        let runner = Arc::clone(fx.runner());
        let call =
            std::thread::spawn(move || runner.structured_set_config_option("h1", "model", "haiku"));
        started_rx.recv_timeout(Duration::from_secs(10)).unwrap();

        // Releases the pick once the lifecycle call is done, or after a bound
        // so that one waiting on the pick fails here instead of hanging.
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let watchdog = std::thread::spawn(move || {
            let in_time = done_rx.recv_timeout(Duration::from_secs(10)).is_ok();
            release_tx.send(()).unwrap();
            in_time
        });
        if stop {
            assert!(fx.runner().stop_harness("h1"));
        } else {
            restart(&fx);
            fx.runner().reconcile_now();
            assert_eq!(state.starts(), 2);
        }
        done_tx.send(()).unwrap();

        assert!(watchdog.join().unwrap(), "stop: {stop}");
        assert_eq!(call.join().unwrap(), Err(SetConfigError::NoSession));
        assert!(saved(&fx).is_empty(), "stop: {stop}");
    }
}
