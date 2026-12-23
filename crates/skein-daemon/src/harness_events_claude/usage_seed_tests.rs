//! Subagent transcripts written before an attach get their `api_usage` rows
//! (#1116).

use super::ClaudeEventsManager;
use super::resync_tests::t425_jsonl;
use super::tests::{append_block, wait_for};
use super::usage_close_tests::{T1, attach, attach_with, chunk, later, open_db, usage};
use crate::event_sink::EventSink;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

const TOOL_RESULT: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]}}"#;

/// A session with one subagent file holding `rows`.
fn session_with_subagent(dir: &TempDir, rows: &[&str]) -> (PathBuf, PathBuf) {
    let path = dir.path().join("session.jsonl");
    fs::write(&path, "").unwrap();
    let sub_dir = skein_harness::claude::subagents_dir(&path).unwrap();
    fs::create_dir_all(&sub_dir).unwrap();
    fs::write(
        sub_dir.join("agent-a1.meta.json"),
        r#"{"agentType":"explore","description":"Map the tailer"}"#,
    )
    .unwrap();
    let sub = sub_dir.join("agent-a1.jsonl");
    fs::write(&sub, t425_jsonl(rows)).unwrap();
    (path, sub)
}

fn sub_row(msg: &str, out: i64) -> (String, i64, Option<String>) {
    (msg.to_owned(), out, Some("a1".to_owned()))
}

/// A response with no terminal stop reason: the subagent is still live.
fn running(msg: &str, out: u64) -> String {
    chunk(msg, out, T1).replace("end_turn", "tool_use")
}

#[test]
fn history_of_a_subagent_is_recorded_at_attach_and_once() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let (path, _) = session_with_subagent(
        &dir,
        &[
            &running("msg_1", 6),
            &running("msg_1", 185),
            TOOL_RESULT,
            &running("msg_2", 40),
        ],
    );
    attach(&manager, &db, &path);
    assert_eq!(usage(&db), [sub_row("msg_1", 185)]);
    let payloads = db.recent_harness_actions_by_harness("h1", -1, 100).unwrap();
    assert!(payloads[0].payload.contains(r#""agent_type":"explore""#));

    manager.close_usage_once(later());
    let both = [sub_row("msg_1", 185), sub_row("msg_2", 40)];
    assert_eq!(usage(&db), both);

    attach(&manager, &db, &path);
    manager.close_usage_once(later());
    manager.detach("h1");
    manager.close_usage_once(later());
    assert_eq!(usage(&db), both);
}

#[test]
fn a_finished_subagents_last_response_is_recorded_at_attach() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let (path, _) = session_with_subagent(&dir, &[&chunk("msg_1", 40, T1)]);
    attach(&manager, &db, &path);
    assert_eq!(usage(&db), [sub_row("msg_1", 40)]);
}

#[test]
fn a_detached_session_closes_its_subagents_once_all_are_quiet() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let (path, sub) = session_with_subagent(&dir, &[&running("msg_1", 40)]);
    attach(&manager, &db, &path);
    manager.detach("h1");

    // The main file is old enough by then, the subagent file is not.
    let at = later();
    let newer = std::time::SystemTime::UNIX_EPOCH
        + std::time::Duration::from_millis(u64::try_from(at).unwrap());
    fs::OpenOptions::new()
        .append(true)
        .open(&sub)
        .unwrap()
        .set_modified(newer)
        .unwrap();
    manager.close_usage_once(at);
    assert_eq!(usage(&db), []);
    assert_eq!(db.usage_close_pending().unwrap().len(), 1);
    manager.close_usage_once(at + at);
    assert_eq!(usage(&db), [sub_row("msg_1", 40)]);
}

/// The payloads of the broadcast `api_usage` rows.
#[derive(Default)]
struct UsageBroadcasts(Mutex<Vec<String>>);

impl EventSink for UsageBroadcasts {
    fn emit_json(&self, _event: &str, payload: String) -> Result<(), String> {
        if payload.contains("api_usage") {
            self.0.lock().unwrap().push(payload);
        }
        Ok(())
    }
}

/// History and the quiet close store rows silently; a response the live tail
/// closes is still broadcast.
#[test]
fn only_a_live_closed_response_is_broadcast() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let sink = Arc::new(UsageBroadcasts::default());
    let broadcasts = || sink.0.lock().unwrap().len();
    let (path, _) = session_with_subagent(&dir, &[&chunk("msg_sub", 40, T1)]);
    fs::write(&path, t425_jsonl(&[&chunk("msg_main", 50, T1)])).unwrap();

    attach_with(&manager, &db, &path, Some(sink.clone()));
    assert_eq!(usage(&db), [sub_row("msg_sub", 40)]);
    assert_eq!(broadcasts(), 0, "attach");
    manager.close_usage_once(later());
    assert_eq!(usage(&db).len(), 2);
    assert_eq!(broadcasts(), 0, "quiet close");

    let live = chunk("msg_live", 60, T1);
    append_block(&path, &[&live, r#"{"type":"system"}"#]);
    wait_for(|| broadcasts() == 1, "the live row's broadcast");
    assert_eq!(usage(&db).len(), 3);
}

#[test]
fn a_row_glued_to_a_torn_subagent_fragment_is_processed() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let (path, sub) = session_with_subagent(&dir, &[]);
    let torn = running("msg_0", 7);
    fs::write(&sub, &torn[..40]).unwrap();
    attach(&manager, &db, &path);

    let glued = running("msg_1", 40);
    append_block(&sub, &[&glued, TOOL_RESULT]);
    // The subagents dir has its own watch; a main write ticks it regardless.
    wait_for(
        || {
            append_block(&path, &[r#"{"type":"system"}"#]);
            !usage(&db).is_empty()
        },
        "the glued row",
    );
    assert_eq!(usage(&db), [sub_row("msg_1", 40)]);
}
