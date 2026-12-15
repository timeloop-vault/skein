use serde_json::json;

use super::{parse_config_options, set_mode_current};

#[test]
fn set_mode_current_changes_only_the_mode_entry() {
    let mut got = parse(&json!([
        {"id": "mode", "name": "Mode", "currentValue": "bypassPermissions",
         "options": [{"value": "default", "name": "Default"}]},
        {"id": "model", "name": "Model", "currentValue": "opus",
         "options": [{"value": "opus", "name": "Opus"}]}
    ]));
    set_mode_current(&mut got, "default");
    assert_eq!(got[0].current_value, "default");
    assert_eq!(got[1].current_value, "opus");
    set_mode_current(&mut got[1..], "x");
    assert_eq!(got[1].current_value, "opus", "no mode entry, no change");
}

fn parse(options: &serde_json::Value) -> Vec<skein_proto::harness_update::ConfigOption> {
    parse_config_options(&json!({"configOptions": options})).unwrap()
}

#[test]
fn a_full_entry_keeps_every_field() {
    let got = parse(&json!([{
        "id": "model", "name": "Model", "description": "d", "category": "model",
        "type": "select", "currentValue": "opus",
        "options": [{"value": "opus", "name": "Opus", "description": "big"},
                    {"value": "haiku", "name": "Haiku"}]
    }]));
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id, "model");
    assert_eq!(got[0].description.as_deref(), Some("d"));
    assert_eq!(got[0].category.as_deref(), Some("model"));
    assert_eq!(got[0].current_value, "opus");
    assert_eq!(got[0].options[0].description.as_deref(), Some("big"));
    assert_eq!(got[0].options[1].description, None);
}

#[test]
fn a_minimal_entry_without_type_is_kept() {
    let got = parse(&json!([{
        "id": "fast", "name": "Fast", "currentValue": "off",
        "options": [{"value": "off", "name": "Off"}]
    }]));
    assert_eq!(got.len(), 1);
    assert_eq!(
        (got[0].description.clone(), got[0].category.clone()),
        (None, None)
    );
}

#[test]
fn both_key_spellings_are_read() {
    let got = parse(&json!([{
        "configId": "effort", "name": "Effort", "current_value": "high",
        "options": [{"value": "high", "name": "High"}]
    }]));
    assert_eq!(
        (got[0].id.as_str(), got[0].current_value.as_str()),
        ("effort", "high")
    );
}

#[test]
fn the_agent_entry_is_dropped() {
    let got = parse(&json!([
        {"id": "agent", "name": "Agent", "currentValue": "x",
         "options": [{"value": "x", "name": "X"}]},
        {"id": "mode", "name": "Mode", "currentValue": "plan",
         "options": [{"value": "plan", "name": "Plan"}]}
    ]));
    assert_eq!(
        got.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
        ["mode"]
    );
}

#[test]
fn entries_that_do_not_fit_are_skipped() {
    let got = parse(&json!([
        {"id": "a", "name": "A", "type": "boolean", "currentValue": "x", "options": []},
        {"id": "b", "name": "B", "currentValue": true, "options": []},
        {"id": "c", "name": "C", "currentValue": "x",
         "options": [{"group": "g", "options": []}]},
        {"id": "d", "name": "D", "currentValue": "x"},
        {"id": "ok", "name": "Ok", "currentValue": "x", "options": []}
    ]));
    assert_eq!(
        got.iter().map(|o| o.id.as_str()).collect::<Vec<_>>(),
        ["ok"]
    );
}

#[test]
fn no_array_is_none() {
    assert!(parse_config_options(&json!({})).is_none());
    assert!(parse_config_options(&json!({"configOptions": 3})).is_none());
}
