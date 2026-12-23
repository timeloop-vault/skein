//! Writing the `api_usage` row of a transcript's last response (#1116).
//!
//! A response is closed by the row after it, so the last one of a session or
//! subagent has none. It is closed once its file has been quiet long enough
//! that it cannot still be streaming: in place while the adapter is attached,
//! or from a stored to-do after a detach. A thread of its own does both.

use std::collections::HashSet;
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use parking_lot::Mutex;
use skein_harness::claude::{read_subagent_meta, subagent_id_from_path, subagents_dir};

use super::adapter::{Adapter, Registry, TailState};
use super::persist::persist_extracted_batch;
use super::supervise::panic_message;
use crate::db::{Database, NewHarnessAction, UsageClosePending};
use crate::harness_actions_claude::api_usage::api_usage_action;
use crate::harness_kind::HarnessKind;
use crate::usage_rebuild::transcript;

const CLOSE_INTERVAL: Duration = Duration::from_mins(1);
/// Rows per insert, so one transaction never holds the db lock for long.
const BATCH: usize = 500;

/// Store a to-do for an adapter that is going away. Nothing for an adapter
/// that writes no actions.
pub(super) fn record_pending(adapter: &Adapter, now_ms: i64) {
    let Some(recipe) = &adapter.reattach_recipe else {
        return;
    };
    let path = adapter.state.lock().path.to_string_lossy().into_owned();
    let row = UsageClosePending {
        harness_id: recipe.harness_id.clone(),
        room_id: recipe.room_id.clone(),
        path,
        detached_ms: now_ms,
    };
    if let Err(e) = recipe.db.save_usage_close_pending(&row) {
        tracing::warn!(harness_id = %row.harness_id, error = %e,
            "claude_events: could not store the usage close to-do");
    }
}

/// The closing pass and what it has already warned about.
#[derive(Default)]
pub(super) struct UsageCloser {
    /// `(harness_id, path)` of to-dos whose failure was logged.
    warned: HashSet<(String, String)>,
}

impl UsageCloser {
    /// One pass: the attached adapters, then the stored to-dos.
    pub(super) fn pass(&mut self, inner: &Arc<Mutex<Registry>>, db: &Database, now_ms: i64) {
        let states: Vec<(String, Arc<Mutex<TailState>>)> = inner
            .lock()
            .adapters
            .iter()
            .map(|(id, a)| (id.clone(), Arc::clone(&a.state)))
            .collect();
        let attached: HashSet<(String, String)> = states
            .into_iter()
            .map(|(id, state)| {
                let path = close_quiet(&state, now_ms);
                (id, path.to_string_lossy().into_owned())
            })
            .collect();

        let todos = match db.usage_close_pending() {
            Ok(todos) => todos,
            Err(e) => {
                tracing::debug!(error = %e, "claude_events: could not read usage close to-dos");
                return;
            }
        };
        for todo in todos {
            let key = (todo.harness_id.clone(), todo.path.clone());
            // The adapter on that transcript covers it.
            if attached.contains(&key) {
                continue;
            }
            match close_detached(db, &todo, now_ms) {
                Ok(()) => {
                    self.warned.remove(&key);
                }
                Err(e) => {
                    if self.warned.insert(key) {
                        tracing::warn!(harness_id = %todo.harness_id, path = %todo.path, error = %e,
                            "claude_events: could not close a detached session's usage; will retry");
                    }
                }
            }
        }
    }
}

/// Fully read by the tail, and too old to still be streaming.
fn is_quiet(path: &Path, last_pos: u64, now_ms: i64) -> bool {
    fs::metadata(path).is_ok_and(|m| m.len() == last_pos) && transcript::is_settled(path, now_ms)
}

/// Close and persist, without broadcasting, the pending responses of an
/// attached state's quiet files. A torn line left in `partial` does not hold
/// this back: a settled file will not complete it. Returns the state's
/// transcript path.
fn close_quiet(state: &Mutex<TailState>, now_ms: i64) -> PathBuf {
    let mut guard = state.lock();
    let s = &mut *guard;
    let path = s.path.clone();
    let Some(ap) = s.actions.as_mut() else {
        return path;
    };
    let mut rows = Vec::new();
    if is_quiet(&s.path, s.last_pos, now_ms) {
        rows.extend(ap.extractor.close_response());
    }
    for (agent_id, tail) in &mut s.subagents {
        if is_quiet(&tail.path, tail.last_pos, now_ms)
            && let Some(resp) = tail.responses.finish()
        {
            rows.push(api_usage_action(
                &resp,
                Some((agent_id, tail.agent_type.as_deref())),
            ));
        }
    }
    persist_extracted_batch(ap, rows);
    path
}

/// Handle one to-do: drop it when the transcript is gone, leave it while any
/// of its files may still be written, else write its rows and drop it.
fn close_detached(db: &Database, todo: &UsageClosePending, now_ms: i64) -> Result<(), String> {
    let Some(rows) = detached_rows(todo, now_ms).map_err(|e| e.to_string())? else {
        return Ok(());
    };
    for batch in rows.chunks(BATCH) {
        db.record_harness_actions(
            &todo.harness_id,
            &todo.room_id,
            Some(HarnessKind::Claude.as_str()),
            batch,
        )?;
    }
    db.finish_usage_close_pending(todo)
}

/// The rows a to-do owes, `None` to wait. A missing transcript owes none.
fn detached_rows(
    todo: &UsageClosePending,
    now_ms: i64,
) -> io::Result<Option<Vec<NewHarnessAction>>> {
    let main = Path::new(&todo.path);
    if let Err(e) = fs::metadata(main) {
        return if e.kind() == ErrorKind::NotFound {
            Ok(Some(Vec::new()))
        } else {
            Err(e)
        };
    }
    let mut files: Vec<(PathBuf, Option<String>)> = vec![(main.to_path_buf(), None)];
    if let Some(dir) = subagents_dir(main) {
        match fs::read_dir(dir) {
            Ok(entries) => {
                for entry in entries {
                    let path = entry?.path();
                    if let Some(id) = subagent_id_from_path(&path) {
                        files.push((path, Some(id)));
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    if !files
        .iter()
        .all(|(path, _)| transcript::is_settled(path, now_ms))
    {
        return Ok(None);
    }
    let mut rows = Vec::new();
    for (path, agent_id) in files {
        let file = transcript::read(&path, agent_id.is_none(), now_ms)?;
        if file.deferred.is_some() {
            return Ok(None);
        }
        let agent_type = agent_id
            .as_ref()
            .and_then(|_| read_subagent_meta(&path))
            .and_then(|m| m.agent_type);
        for response in file.responses {
            let agent = agent_id.as_deref().map(|id| (id, agent_type.as_deref()));
            let action = api_usage_action(&response, agent);
            // Without a source the unique index cannot dedupe it.
            if action.source.is_none() || action.timestamp_ms > todo.detached_ms {
                continue;
            }
            rows.push(NewHarnessAction {
                timestamp_ms: action.timestamp_ms,
                kind: action.kind,
                payload: action.payload,
                source: action.source,
            });
        }
    }
    Ok(Some(rows))
}

/// Started by `ClaudeEventsManager::new` only. Holds weak references, so it
/// exits once the manager is gone.
pub(super) fn spawn_usage_close_thread(inner: Weak<Mutex<Registry>>, db: Weak<Database>) {
    let spawned = thread::Builder::new()
        .name("skein-usage-close".to_string())
        .spawn(move || {
            let mut closer = UsageCloser::default();
            loop {
                thread::sleep(CLOSE_INTERVAL);
                let (Some(inner), Some(db)) = (inner.upgrade(), db.upgrade()) else {
                    break;
                };
                if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    closer.pass(&inner, &db, crate::review::now_ms());
                })) {
                    tracing::error!(
                        panic = %panic_message(&panic),
                        "claude_events: usage close pass panicked; retrying next interval"
                    );
                }
            }
        });
    if let Err(e) = spawned {
        tracing::error!(error = %e, "claude_events: failed to spawn the usage close thread");
    }
}

/// The attached half of a pass, on a hand-driven state.
#[cfg(test)]
pub(super) fn close_quiet_for_test(state: &Mutex<TailState>, now_ms: i64) {
    close_quiet(state, now_ms);
}
