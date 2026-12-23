//! Which model `context_sizes` reports (#342).

use std::collections::HashMap;

use serde_json::json;

use super::*;
use crate::db::test_support::fresh_db;

fn put(db: &Database, kind: Option<&str>, payload: &str) {
    db.record_harness_action("h", "r1", 0, "turn_cost", payload, None, kind)
        .unwrap();
}

fn claude(db: &Database, model: &str) {
    let payload = json!({"model": model, "usage": {"input_tokens": 1}});
    put(db, Some("claude"), &payload.to_string());
}

fn opencode(db: &Database, session: &str, provider: Option<&str>, model: Option<&str>) {
    let payload = json!({
        "tokens": {"input": 1},
        "model": model,
        "provider": provider,
        "session_id": session,
    });
    put(db, Some("opencode"), &payload.to_string());
}

fn size(db: &Database, session: Option<&str>) -> Option<HarnessContextSize> {
    let sessions: HashMap<String, String> = session
        .map(|s| ("h".to_owned(), s.to_owned()))
        .into_iter()
        .collect();
    context_sizes(db, &["h".to_owned()], &sessions)
        .unwrap()
        .pop()
}

fn model(db: &Database, session: Option<&str>) -> Option<String> {
    size(db, session).expect("a size row").model
}

#[test]
fn claude_newest_model_wins_after_a_switch() {
    let (_dir, db) = fresh_db();
    claude(&db, "claude-sonnet-4-5-20250929");
    claude(&db, "claude-opus-4-7");
    let got = size(&db, None).unwrap();
    assert_eq!(got.model.as_deref(), Some("claude-opus-4-7"));
    assert_eq!(got.model_short.as_deref(), Some("opus 4.7"));
}

#[test]
fn claude_synthetic_falls_back_to_the_earlier_real_model() {
    let (_dir, db) = fresh_db();
    claude(&db, "claude-opus-4-7");
    claude(&db, "<synthetic>");
    claude(&db, "");
    assert_eq!(model(&db, None).as_deref(), Some("claude-opus-4-7"));
}

#[test]
fn a_row_without_a_kind_is_claude_only_with_usage() {
    let (_dir, db) = fresh_db();
    put(&db, None, r#"{"model":"m-old","usage":{"input_tokens":1}}"#);
    assert_eq!(model(&db, None).as_deref(), Some("m-old"));
    let (_dir, db) = fresh_db();
    put(&db, None, r#"{"model":"m-oc","tokens":{"input":1}}"#);
    assert_eq!(model(&db, None), None);
}

#[test]
fn other_kinds_report_no_model() {
    let (_dir, db) = fresh_db();
    put(
        &db,
        Some("hermes"),
        r#"{"model":"m","usage":{"input_tokens":1}}"#,
    );
    // Hermes is no context-size source either, so there is no row at all.
    assert_eq!(size(&db, None), None);
}

#[test]
fn opencode_joins_provider_and_model() {
    let (_dir, db) = fresh_db();
    opencode(&db, "s", Some("anthropic"), Some("claude-opus-4-7"));
    let got = size(&db, Some("s")).unwrap();
    assert_eq!(got.model.as_deref(), Some("anthropic/claude-opus-4-7"));
    assert_eq!(got.model_short.as_deref(), Some("opus 4.7"));
    opencode(&db, "s", None, Some("some-model"));
    let got = size(&db, Some("s")).unwrap();
    assert_eq!(got.model.as_deref(), Some("some-model"));
    assert_eq!(got.model_short.as_deref(), Some("some-model"));
}

#[test]
fn opencode_ignores_a_newer_child_session() {
    let (_dir, db) = fresh_db();
    opencode(&db, "own", None, Some("mine"));
    opencode(&db, "child", None, Some("theirs"));
    assert_eq!(model(&db, Some("own")).as_deref(), Some("mine"));
}

#[test]
fn opencode_shows_no_model_when_the_newest_own_step_lost_it() {
    let (_dir, db) = fresh_db();
    opencode(&db, "own", None, Some("a"));
    opencode(&db, "own", None, None);
    assert_eq!(model(&db, Some("own")), None);
    opencode(&db, "own", None, Some(""));
    assert_eq!(model(&db, Some("own")), None);
    opencode(&db, "own", None, Some("b"));
    assert_eq!(model(&db, Some("own")).as_deref(), Some("b"));
}

#[test]
fn opencode_has_no_model_for_another_or_no_session() {
    let (_dir, db) = fresh_db();
    opencode(&db, "before-new", None, Some("m"));
    put(
        &db,
        Some("opencode"),
        r#"{"tokens":{"input":2},"model":"old"}"#,
    );
    assert_eq!(model(&db, Some("after-new")), None);
    assert_eq!(model(&db, None), None);
}

#[test]
fn no_turns_give_no_row() {
    let (_dir, db) = fresh_db();
    assert_eq!(size(&db, Some("s")), None);
}

#[test]
fn a_malformed_payload_does_not_fail_the_reply() {
    let (_dir, db) = fresh_db();
    claude(&db, "claude-opus-4-7");
    put(&db, Some("claude"), "{not json");
    // The newest row gives no token count, so the harness has no reply row.
    assert_eq!(size(&db, None), None);
    put(&db, Some("claude"), r#"{"usage":{"input_tokens":2}}"#);
    assert_eq!(model(&db, None).as_deref(), Some("claude-opus-4-7"));
}

#[test]
fn absent_fields_are_omitted_from_the_json() {
    let (_dir, db) = fresh_db();
    put(&db, Some("claude"), r#"{"usage":{"input_tokens":1}}"#);
    assert_eq!(
        serde_json::to_value(size(&db, None).unwrap()).unwrap(),
        json!({"harnessId": "h", "tokens": 1, "timestampMs": 0})
    );
}
