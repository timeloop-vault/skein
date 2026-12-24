//! The pure decisions of the saved session options (#963). The runner side is
//! in `tests/structured/options.rs`.

use std::collections::BTreeMap;

use skein_proto::harness_update::{ConfigOption, ConfigOptionValue, HarnessUpdate};

use super::{
    DroppedOption, ReapplyStep, SaveChange, judge_reply, note_confirmed, overlay_confirmed,
    overlay_update, reapply, reapply_step, save_change, start_defaults,
};
use crate::acp::AcpError;

/// An option on `current` that offers `values`.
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

fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn rpc() -> AcpError {
    AcpError::Rpc {
        code: -32602,
        message: "no".to_owned(),
    }
}

fn dropped(config_id: &'static str, value: &str) -> DroppedOption {
    DroppedOption {
        config_id,
        value: value.to_owned(),
    }
}

#[test]
fn reapply_step_covers_every_case() {
    let list = [option("model", "opus", &["opus", "haiku"])];
    let value = |v: &str| v.to_owned();
    let cases = [
        (map(&[]), "model", ReapplyStep::Skip),
        (map(&[("effort", "high")]), "model", ReapplyStep::Skip),
        (map(&[("model", "opus")]), "model", ReapplyStep::Keep),
        (
            map(&[("model", "haiku")]),
            "model",
            ReapplyStep::Send {
                value: value("haiku"),
            },
        ),
        (
            map(&[("model", "gone")]),
            "model",
            ReapplyStep::Drop {
                value: value("gone"),
            },
        ),
        // The list has no `effort` option at all: the saved value is left alone.
        (map(&[("effort", "high")]), "effort", ReapplyStep::Skip),
    ];
    for (saved, id, want) in cases {
        assert_eq!(reapply_step(&list, &saved, id), want, "{id} {saved:?}");
    }
}

#[test]
fn a_current_value_the_option_does_not_offer_is_dropped() {
    let list = [option("model", "old", &["opus"])];
    assert_eq!(
        reapply_step(&list, &map(&[("model", "old")]), "model"),
        ReapplyStep::Drop {
            value: "old".to_owned()
        }
    );
}

#[test]
fn judge_reply_covers_every_case() {
    let ok = |current: &str| Ok(Some(vec![option("model", current, &["opus", "haiku"])]));
    // (reply, drop, has list, unanswered)
    let cases = [
        ("confirmed", ok("haiku"), false, true, false),
        ("another current", ok("opus"), true, true, false),
        (
            "option gone",
            Ok(Some(vec![option("effort", "haiku", &[])])),
            true,
            true,
            false,
        ),
        ("empty list", Ok(Some(Vec::new())), false, false, false),
        ("no list", Ok(None), false, false, false),
        ("rpc", Err(rpc()), true, false, false),
        ("closed", Err(AcpError::Closed), false, false, true),
        ("timeout", Err(AcpError::Timeout), false, false, true),
        ("io", Err(AcpError::Io("x".to_owned())), false, false, true),
        (
            "protocol",
            Err(AcpError::Protocol("x".to_owned())),
            false,
            false,
            true,
        ),
    ];
    for (name, reply, drop, has_list, unanswered) in cases {
        let judged = judge_reply("model", "haiku", reply);
        assert_eq!(judged.drop, drop, "{name}");
        assert_eq!(judged.list.is_some(), has_list, "{name}");
        assert_eq!(judged.unanswered.is_some(), unanswered, "{name}");
    }
}

#[test]
fn reapply_sets_model_then_effort_and_judges_effort_against_the_model_reply() {
    // The start model offers no `max`; the saved model does.
    let initial = vec![
        option("effort", "low", &["low"]),
        option("model", "opus", &["opus", "haiku"]),
    ];
    let after_model = vec![
        option("effort", "low", &["low", "max"]),
        option("model", "haiku", &["opus", "haiku"]),
    ];
    let after_effort = vec![
        option("effort", "max", &["low", "max"]),
        option("model", "haiku", &["opus", "haiku"]),
    ];
    let mut calls = Vec::new();
    let done = reapply(
        initial,
        &map(&[("effort", "max"), ("model", "haiku")]),
        |id, value| {
            calls.push((id.to_owned(), value.to_owned()));
            Ok(Some(if id == "model" {
                after_model.clone()
            } else {
                after_effort.clone()
            }))
        },
    );
    assert_eq!(
        calls,
        [
            ("model".to_owned(), "haiku".to_owned()),
            ("effort".to_owned(), "max".to_owned())
        ]
    );
    assert_eq!(done.options, after_effort);
    assert_eq!(done.dropped, []);
    assert!(done.unanswered.is_none());
}

#[test]
fn reapply_drops_an_effort_the_new_model_no_longer_offers_without_sending_it() {
    let initial = vec![
        option("model", "opus", &["opus", "haiku"]),
        option("effort", "low", &["low", "max"]),
    ];
    let after_model = vec![
        option("model", "haiku", &["opus", "haiku"]),
        option("effort", "low", &["low"]),
    ];
    let mut calls = 0;
    let done = reapply(
        initial,
        &map(&[("model", "haiku"), ("effort", "max")]),
        |_, _| {
            calls += 1;
            Ok(Some(after_model.clone()))
        },
    );
    assert_eq!(calls, 1);
    assert_eq!(done.options, after_model);
    assert_eq!(done.dropped, [dropped("effort", "max")]);
}

#[test]
fn reapply_leaves_an_effort_alone_when_the_new_model_has_no_effort_option() {
    let initial = vec![
        option("model", "opus", &["opus", "haiku"]),
        option("effort", "low", &["low", "max"]),
    ];
    let after_model = vec![option("model", "haiku", &["opus", "haiku"])];
    let mut calls = 0;
    let done = reapply(
        initial,
        &map(&[("model", "haiku"), ("effort", "max")]),
        |_, _| {
            calls += 1;
            Ok(Some(after_model.clone()))
        },
    );
    assert_eq!(calls, 1);
    assert_eq!(done.dropped, []);
}

#[test]
fn reapply_keeps_going_after_a_drop_and_stops_at_an_unanswered_call() {
    let initial = vec![
        option("model", "opus", &["opus", "haiku"]),
        option("effort", "low", &["low", "max"]),
    ];
    let saved = map(&[("model", "haiku"), ("effort", "max")]);

    let mut calls = 0;
    let done = reapply(initial.clone(), &saved, |_, _| {
        calls += 1;
        Err(rpc())
    });
    assert_eq!(calls, 2);
    assert_eq!(done.options, initial);
    assert_eq!(
        done.dropped,
        [dropped("model", "haiku"), dropped("effort", "max")]
    );

    let mut calls = 0;
    let done = reapply(initial.clone(), &saved, |_, _| {
        calls += 1;
        Err(AcpError::Timeout)
    });
    assert_eq!(calls, 1);
    assert_eq!(done.options, initial);
    assert_eq!(done.dropped, []);
    assert_eq!(done.unanswered.map(|(id, _)| id), Some("model"));
}

#[test]
fn reapply_confirms_a_kept_value_only_when_a_set_reply_shows_it() {
    let initial = vec![
        option("model", "opus", &["opus", "haiku"]),
        option("effort", "low", &["low", "max"]),
    ];
    let after_model = vec![
        option("model", "haiku", &["opus", "haiku"]),
        option("effort", "max", &["low", "max"]),
    ];
    let mut calls = 0;
    let done = reapply(
        initial.clone(),
        &map(&[("model", "haiku"), ("effort", "max")]),
        |_, _| {
            calls += 1;
            Ok(Some(after_model.clone()))
        },
    );
    assert_eq!(calls, 1);
    assert_eq!(
        done.confirmed,
        map(&[("model", "haiku"), ("effort", "max")])
    );

    // Only the start list shows the value.
    let done = reapply(initial, &map(&[("effort", "low")]), |id, _| {
        panic!("sent {id}")
    });
    assert_eq!(done.confirmed, map(&[]));
}

#[test]
fn reapply_never_sends_mode_fast_or_ultracode() {
    let initial = vec![
        option("mode", "default", &["default", "plan"]),
        option("fast", "off", &["off", "on"]),
        option("ultracode", "off", &["off", "on"]),
    ];
    let saved = map(&[("mode", "plan"), ("fast", "on"), ("ultracode", "on")]);
    let done = reapply(initial.clone(), &saved, |id, _| panic!("sent {id}"));
    assert_eq!(done.options, initial);
    assert_eq!(done.dropped, []);
}

#[test]
fn start_defaults_are_the_current_values_of_the_saved_ids_only() {
    let list = [
        option("mode", "default", &[]),
        option("model", "opus", &[]),
        option("fast", "off", &[]),
        option("effort", "low", &[]),
    ];
    assert_eq!(
        start_defaults(&list),
        map(&[("model", "opus"), ("effort", "low")])
    );
    assert!(start_defaults(&[]).is_empty());
}

#[test]
fn save_change_takes_the_confirmed_value_and_removes_the_start_default() {
    let defaults = map(&[("model", "opus")]);
    let reply = |current: &str| [option("model", current, &[])];
    assert_eq!(
        save_change(&reply("haiku-4"), "model", &defaults),
        Some(SaveChange::Set("haiku-4".to_owned()))
    );
    assert_eq!(
        save_change(&reply("opus"), "model", &defaults),
        Some(SaveChange::Remove)
    );
    // No start default known: every confirmed value is a preference.
    assert_eq!(
        save_change(&[option("effort", "low", &[])], "effort", &defaults),
        Some(SaveChange::Set("low".to_owned()))
    );
}

#[test]
fn save_change_is_none_for_an_unsaved_id_or_one_the_reply_lacks() {
    let defaults = map(&[]);
    for id in ["mode", "fast", "ultracode", "agent"] {
        assert_eq!(
            save_change(&[option(id, "x", &[])], id, &defaults),
            None,
            "{id}"
        );
    }
    assert_eq!(
        save_change(&[option("effort", "x", &[])], "model", &defaults),
        None
    );
    assert_eq!(save_change(&[], "model", &defaults), None);
}

#[test]
fn overlay_confirmed_covers_every_case() {
    let list = || {
        vec![
            option("mode", "default", &["default", "plan"]),
            option("model", "opus", &["opus", "haiku"]),
        ]
    };
    // (confirmed, the model shown)
    let cases = [
        ("applied", map(&[("model", "haiku")]), "haiku"),
        ("not offered", map(&[("model", "gone")]), "opus"),
        ("option absent", map(&[("effort", "high")]), "opus"),
        ("nothing confirmed", map(&[]), "opus"),
    ];
    for (name, confirmed, model) in cases {
        let mut options = list();
        overlay_confirmed(&mut options, &confirmed);
        let mut want = list();
        model.clone_into(&mut want[1].current_value);
        assert_eq!(options, want, "{name}");
    }
}

#[test]
fn overlay_update_changes_option_updates_only() {
    let confirmed = map(&[("model", "haiku")]);
    let listing = |current: &str| HarnessUpdate::ConfigOptionUpdate {
        config_options: vec![option("model", current, &["opus", "haiku"])],
    };
    let mut update = listing("opus");
    overlay_update(&mut update, &confirmed);
    assert_eq!(update, listing("haiku"));

    let other = HarnessUpdate::CurrentModeUpdate {
        current_mode_id: "plan".to_owned(),
    };
    let mut update = other.clone();
    overlay_update(&mut update, &confirmed);
    assert_eq!(update, other);
}

#[test]
fn note_confirmed_records_saved_ids_and_refreshes_the_known_ones() {
    let reply = |model: &str, effort: &str| {
        [
            option("mode", "plan", &[]),
            option("model", model, &[]),
            option("effort", effort, &[]),
            option("ultracode", "on", &[]),
        ]
    };
    let mut confirmed = map(&[]);
    for id in ["mode", "ultracode"] {
        note_confirmed(&mut confirmed, &reply("opus", "low"), id);
    }
    assert_eq!(confirmed, map(&[]));

    // A model pick does not add an effort nobody confirmed.
    note_confirmed(&mut confirmed, &reply("haiku", "low"), "model");
    assert_eq!(confirmed, map(&[("model", "haiku")]));

    // A confirmed effort follows a model pick that changed it.
    note_confirmed(&mut confirmed, &reply("haiku", "high"), "effort");
    note_confirmed(&mut confirmed, &reply("sonnet", "low"), "model");
    assert_eq!(confirmed, map(&[("model", "sonnet"), ("effort", "low")]));

    // A reply that no longer lists a known id leaves it.
    note_confirmed(&mut confirmed, &[option("model", "opus", &[])], "model");
    assert_eq!(confirmed, map(&[("model", "opus"), ("effort", "low")]));
}
