//! A session's last response gets its `api_usage` row once quiet (#1116),
//! attached or detached.

use super::adapter::ActionPersistence;
use super::resync_tests::{t425_jsonl, t425_persistence, t425_state, t425_tick};
use super::tests::append_block;
use super::{ClaudeEventsManager, ProcessFreshness};
use crate::db::{Database, UsageClosePending};
use crate::harness_actions_claude::ActionExtractor;
use crate::usage_rebuild::transcript::SETTLED_MS;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;

pub(super) fn chunk(msg: &str, out: u64, ts: &str) -> String {
    format!(
        r#"{{"type":"assistant","requestId":"req_{msg}","timestamp":"{ts}","message":{{"id":"{msg}","model":"claude-x","stop_reason":"end_turn","content":[],"usage":{{"input_tokens":10,"output_tokens":{out}}}}}}}"#
    )
}

pub(super) const T1: &str = "2026-05-15T21:16:20.000Z";
const T2: &str = "2026-05-15T21:16:21.000Z";

/// A time at which a file written just now counts as quiet.
pub(super) fn later() -> i64 {
    crate::review::now_ms() + SETTLED_MS + 60_000
}

pub(super) fn open_db(dir: &TempDir) -> Arc<Database> {
    Arc::new(Database::open(&dir.path().join("t.db")).unwrap())
}

pub(super) fn attach(manager: &ClaudeEventsManager, db: &Arc<Database>, path: &Path) {
    attach_with(manager, db, path, None);
}

pub(super) fn attach_with(
    manager: &ClaudeEventsManager,
    db: &Arc<Database>,
    path: &Path,
    events: Option<crate::event_sink::SharedEventSink>,
) {
    let actions = ActionPersistence {
        extractor: ActionExtractor::new(),
        db: Arc::clone(db),
        harness_id: "h1".into(),
        room_id: "r1".into(),
        cwd: String::new(),
        events,
    };
    manager
        .attach_at_with(
            "h1",
            path.to_path_buf(),
            |_| {},
            Some(actions),
            ProcessFreshness::default(),
        )
        .unwrap();
}

/// `(message_id, output, agent_id)` of every usage row of `h1`, sorted.
pub(super) fn usage(db: &Database) -> Vec<(String, i64, Option<String>)> {
    let mut out: Vec<_> = db
        .recent_harness_actions_by_harness("h1", -1, 100)
        .unwrap()
        .iter()
        .filter(|a| a.kind == crate::db::action_kind::API_USAGE)
        .map(|a| {
            let p: serde_json::Value = serde_json::from_str(&a.payload).unwrap();
            (
                p["message_id"].as_str().unwrap().to_owned(),
                p["usage"]["output"].as_i64().unwrap(),
                p["agent_id"].as_str().map(str::to_owned),
            )
        })
        .collect();
    out.sort();
    out
}

fn row(msg: &str, out: i64) -> (String, i64, Option<String>) {
    (msg.to_owned(), out, None)
}

fn session(dir: &TempDir, rows: &[&str]) -> PathBuf {
    let path = dir.path().join("session.jsonl");
    fs::write(&path, t425_jsonl(rows)).unwrap();
    path
}

#[test]
fn attached_session_closes_its_last_response_after_quiet() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let path = session(&dir, &[&chunk("msg_1", 40, T1)]);
    attach(&manager, &db, &path);

    manager.close_usage_once(crate::review::now_ms());
    assert_eq!(usage(&db), [], "a recent file may still be streaming");
    manager.close_usage_once(later());
    assert_eq!(usage(&db), [row("msg_1", 40)]);

    // A straggler chunk after the close, then another row: nothing new.
    let straggler = chunk("msg_1", 99, T2);
    append_block(&path, &[&straggler, r#"{"type":"system"}"#]);
    manager.close_usage_once(later());
    assert_eq!(usage(&db), [row("msg_1", 40)]);
}

#[test]
fn detached_session_is_closed_after_a_restart() {
    let dir = TempDir::new().unwrap();
    let path = session(&dir, &[&chunk("msg_1", 40, T1)]);
    {
        let db = open_db(&dir);
        let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
        attach(&manager, &db, &path);
        assert!(manager.detach("h1"));
        assert_eq!(usage(&db), [], "detach writes no row");
    }
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    manager.close_usage_once(crate::review::now_ms());
    assert_eq!(usage(&db), []);
    assert_eq!(db.usage_close_pending().unwrap().len(), 1);
    manager.close_usage_once(later());
    assert_eq!(usage(&db), [row("msg_1", 40)]);
    assert_eq!(db.usage_close_pending().unwrap(), []);
}

/// Recent file: neither path writes it early, and the final chunk then gives
/// one row with the final usage.
#[test]
fn a_streaming_response_is_not_written_early() {
    for detach in [false, true] {
        let dir = TempDir::new().unwrap();
        let db = open_db(&dir);
        let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
        let path = session(&dir, &[&chunk("msg_1", 6, T1)]);
        attach(&manager, &db, &path);
        if detach {
            manager.detach("h1");
        }
        manager.close_usage_once(crate::review::now_ms());
        assert_eq!(usage(&db), [], "detach={detach}");

        let last = chunk("msg_1", 185, T1);
        append_block(&path, &[&last]);
        if !detach {
            // The watcher may or may not have read it yet: either way the
            // pass must not close what is unread. A fresh attach reads all.
            attach(&manager, &db, &path);
        }
        manager.close_usage_once(later());
        assert_eq!(usage(&db), [row("msg_1", 185)], "detach={detach}");
    }
}

#[test]
fn unread_bytes_hold_the_close_back_but_a_torn_line_does_not() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("session.jsonl");
    fs::write(&path, t425_jsonl(&[&chunk("msg_1", 6, T1)])).unwrap();
    let (db, actions) = t425_persistence(&dir.path().join("t.db"));
    let state = t425_state(&path, Some(actions));
    {
        let mut s = state.lock();
        s.attached = true;
        s.ever_attached = true;
    }
    t425_tick(&state);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    attach(&manager, &db, &path);
    manager.detach("h1");
    db.delete_usage_close_pending("h1", &path.to_string_lossy())
        .unwrap();

    // Hand-driven state: no watcher, so what is read is exactly what ticked.
    let last = chunk("msg_1", 185, T1);
    let head = &last[..40];
    let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut f, head.as_bytes()).unwrap();
    super::usage_close::close_quiet_for_test(&state, later());
    assert_eq!(usage(&db), [], "unread bytes");
    t425_tick(&state);
    super::usage_close::close_quiet_for_test(&state, crate::review::now_ms());
    assert_eq!(usage(&db), [], "torn line in a recent file");
    super::usage_close::close_quiet_for_test(&state, later());
    assert_eq!(usage(&db), [row("msg_1", 6)], "torn line in a settled file");
}

/// A line torn at attach time is carried, so one completed later is read whole.
#[test]
fn a_line_torn_at_attach_is_read_whole() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let last = chunk("msg_1", 185, T1);
    let (head, rest) = last.split_at(40);
    let path = dir.path().join("session.jsonl");
    fs::write(&path, format!("{}\n{head}", chunk("msg_1", 6, T1))).unwrap();
    attach(&manager, &db, &path);

    let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut f, format!("{rest}\n").as_bytes()).unwrap();
    super::tests::wait_for(
        || {
            manager.close_usage_once(later());
            !usage(&db).is_empty()
        },
        "the completed row",
    );
    assert_eq!(usage(&db), [row("msg_1", 185)]);
}

/// A killed process left half a row; the resumed one appends a whole row
/// right after it, with no newline between.
#[test]
fn a_row_glued_to_a_torn_fragment_is_processed_once() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let torn = chunk("msg_0", 7, T1);
    let path = dir.path().join("session.jsonl");
    fs::write(&path, &torn[..40]).unwrap();
    attach(&manager, &db, &path);

    let glued = chunk("msg_1", 40, T2);
    append_block(&path, &[&glued, r#"{"type":"system"}"#]);
    super::tests::wait_for(|| !usage(&db).is_empty(), "the glued row");
    manager.close_usage_once(later());
    assert_eq!(usage(&db), [row("msg_1", 40)]);
}

#[test]
fn a_todo_for_a_missing_transcript_is_dropped() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let path = session(&dir, &[&chunk("msg_1", 40, T1)]);
    attach(&manager, &db, &path);
    manager.detach("h1");
    fs::remove_file(&path).unwrap();
    manager.close_usage_once(later());
    assert_eq!(db.usage_close_pending().unwrap(), []);
    assert_eq!(usage(&db), []);
}

/// Another process carried the session on after the detach.
#[test]
fn rows_after_the_detach_are_not_credited() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let path = session(
        &dir,
        &[
            &chunk("msg_1", 40, T1),
            r#"{"type":"system"}"#,
            &chunk("msg_2", 50, "2099-01-01T00:00:00.000Z"),
        ],
    );
    db.save_usage_close_pending(&UsageClosePending {
        harness_id: "h1".into(),
        room_id: "r1".into(),
        path: path.to_string_lossy().into_owned(),
        detached_ms: crate::review::now_ms(),
    })
    .unwrap();
    manager.close_usage_once(later());
    assert_eq!(usage(&db), [row("msg_1", 40)]);
    assert_eq!(db.usage_close_pending().unwrap(), []);
}

#[test]
fn attach_clears_its_todo_and_a_session_switch_leaves_one() {
    let dir = TempDir::new().unwrap();
    let db = open_db(&dir);
    let manager = ClaudeEventsManager::new_for_test(Arc::clone(&db));
    let path = session(&dir, &[&chunk("msg_1", 40, T1)]);
    attach(&manager, &db, &path);
    manager.detach("h1");
    assert_eq!(db.usage_close_pending().unwrap().len(), 1);
    attach(&manager, &db, &path);
    assert_eq!(db.usage_close_pending().unwrap(), []);

    // Replaced by an adapter on another transcript, with no detach.
    let other = dir.path().join("other.jsonl");
    attach(&manager, &db, &other);
    let todos = db.usage_close_pending().unwrap();
    assert_eq!(todos.len(), 1);
    assert_eq!(todos[0].path, path.to_string_lossy());
    manager.close_usage_once(later());
    assert_eq!(usage(&db), [row("msg_1", 40)]);
}
