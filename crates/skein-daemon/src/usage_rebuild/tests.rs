//! Fixtures and builders for the usage rebuild (#343). Every id, path and
//! number is invented.

mod basics;
mod gaps;
mod live;
mod owners;
mod probe;
mod run;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::UsageRebuildReport;
use super::pass::{Pace, rebuild};
use crate::db::{
    Database, HarnessAction, NewHarnessAction, Room, UsageRebuildHarnessRow, action_kind,
};
use crate::harness_actions_claude::ActionExtractor;

/// 2026-01-01T00:00:00Z.
const BASE_MS: i64 = 1_767_225_600_000;
/// The clock the pass is given: a day later.
const NOW: i64 = BASE_MS + 24 * 60 * 60 * 1000;
const HOUR_MS: i64 = 60 * 60 * 1000;

fn at(sec: i64) -> i64 {
    BASE_MS + sec * 1000
}

fn iso(sec: i64) -> String {
    format!(
        "2026-01-01T{:02}:{:02}:{:02}.000Z",
        sec / 3600,
        sec / 60 % 60,
        sec % 60
    )
}

/// One assistant chunk of response `id`.
fn chunk(id: &str, uuid: &str, sec: i64, output: u64, stop: &str, content: &Value) -> Value {
    json!({
        "type": "assistant", "uuid": uuid, "requestId": format!("req_{id}"),
        "timestamp": iso(sec),
        "message": {
            "id": format!("msg_{id}"), "model": "claude-test-1", "stop_reason": stop,
            "content": content,
            "usage": {"input_tokens": 3, "cache_creation_input_tokens": 100,
                      "cache_read_input_tokens": 50, "output_tokens": output}
        }
    })
}

/// A whole one-chunk response ending its turn; its uuid is `u_<id>`.
fn reply(id: &str, sec: i64) -> Value {
    let text = json!([{"type": "text", "text": "x"}]);
    chunk(id, &format!("u_{id}"), sec, 7, "end_turn", &text)
}

/// The row that closes the response before it.
fn closer(sec: i64) -> Value {
    json!({"type": "system", "subtype": "turn_duration", "timestamp": iso(sec), "durationMs": 1})
}

fn sidechain(mut row: Value) -> Value {
    row["isSidechain"] = json!(true);
    row
}

struct Fx {
    db_dir: TempDir,
    db: Arc<Database>,
    home: TempDir,
}

impl Fx {
    fn new() -> Self {
        let db_dir = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open(&db_dir.path().join("test.db")).unwrap());
        Self {
            db_dir,
            db,
            home: tempfile::tempdir().unwrap(),
        }
    }

    fn db_path(&self) -> PathBuf {
        self.db_dir.path().join("test.db")
    }

    fn session_path(&self, session: &str) -> PathBuf {
        let dir = self.home.path().join(".claude").join("projects").join("p");
        fs::create_dir_all(&dir).unwrap();
        dir.join(format!("{session}.jsonl"))
    }

    /// Write a transcript that has been quiet for an hour.
    fn session(&self, session: &str, rows: &[Value]) -> PathBuf {
        let path = self.session_path(session);
        write_rows(&path, rows);
        path
    }

    fn subagent_dir(&self, session: &str) -> PathBuf {
        let dir = skein_harness::claude::subagents_dir(&self.session_path(session)).unwrap();
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn subagent(&self, session: &str, agent: &str, agent_type: &str, rows: &[Value]) {
        let dir = self.subagent_dir(session);
        let meta = json!({"agentType": agent_type, "description": "d"});
        fs::write(
            dir.join(format!("agent-{agent}.meta.json")),
            meta.to_string(),
        )
        .unwrap();
        write_rows(&dir.join(format!("agent-{agent}.jsonl")), rows);
    }

    /// History as it was recorded before `api_usage` rows existed.
    fn history(&self, harness: &str, room: &str, rows: &[Value]) {
        let mut extractor = ActionExtractor::new();
        let actions: Vec<NewHarnessAction> = rows
            .iter()
            .flat_map(|r| extractor.ingest(r))
            .filter(|a| a.kind != action_kind::API_USAGE)
            .map(|a| NewHarnessAction {
                timestamp_ms: a.timestamp_ms,
                kind: a.kind,
                payload: a.payload,
                source: a.source,
            })
            .collect();
        self.db
            .record_harness_actions(harness, room, Some("claude"), &actions)
            .unwrap();
    }

    fn event(&self, harness: &str, room: &str, sec: i64) {
        self.db
            .record_harness_event(harness, room, "idle", "running", at(sec), false, None)
            .unwrap();
    }

    fn run(&self, rooms: &[Room]) -> UsageRebuildReport {
        self.run_alive(rooms, &|_| true)
    }

    fn run_alive(&self, rooms: &[Room], alive: &dyn Fn(&str) -> bool) -> UsageRebuildReport {
        let pace = Pace {
            max_sleep: Duration::ZERO,
        };
        rebuild(&self.db, rooms, self.home.path(), NOW, pace, alive).unwrap()
    }

    /// The harness's `api_usage` rows by `source`.
    fn usage(&self, harness: &str) -> Vec<HarnessAction> {
        let mut rows: Vec<HarnessAction> = self
            .db
            .recent_harness_actions_by_harness(harness, -1, 1000)
            .unwrap()
            .into_iter()
            .filter(|a| a.kind == action_kind::API_USAGE)
            .collect();
        rows.sort_by(|a, b| a.source.cmp(&b.source));
        rows
    }

    fn sources(&self, harness: &str) -> Vec<String> {
        self.usage(harness)
            .into_iter()
            .filter_map(|a| a.source)
            .collect()
    }

    fn outcome(&self, harness: &str) -> UsageRebuildHarnessRow {
        self.db
            .usage_rebuild_harnesses()
            .unwrap()
            .into_iter()
            .find(|r| r.harness_id == harness)
            .unwrap_or_else(|| panic!("no outcome for {harness}"))
    }
}

/// Set how long before `now_ms` the file was last written.
fn set_age(path: &Path, now_ms: i64, age_ms: i64) {
    let mtime = UNIX_EPOCH + Duration::from_millis(u64::try_from(now_ms - age_ms).unwrap());
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
}

fn write_rows(path: &Path, rows: &[Value]) {
    let mut text = String::new();
    for row in rows {
        text.push_str(&row.to_string());
        text.push('\n');
    }
    fs::write(path, text).unwrap();
    set_age(path, NOW, HOUR_MS);
}

fn harness(id: &str, kind: &str, session: Option<&str>) -> Value {
    json!({
        "id": id, "kind": kind, "name": "h", "status": "idle",
        "model": "", "tokens": "", "sessionId": session,
    })
}

fn claude(id: &str, session: &str) -> Value {
    harness(id, "claude", Some(session))
}

fn room(id: &str, harnesses: &[Value]) -> Room {
    serde_json::from_value(json!({
        "id": id, "name": "n", "task": "", "status": "idle", "badge": 0,
        "activeHarnessId": "", "harnesses": harnesses,
    }))
    .unwrap()
}
