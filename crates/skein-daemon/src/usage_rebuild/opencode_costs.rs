//! The one-time repair of stored opencode v1 cost rows (#1117). They have no
//! `source`, the live ones no time, and they name no model: these are read
//! back from the matching `step-finish` part of opencode's own store (model
//! and provider from its assistant message), which is only read. A row is
//! changed only when its step is certain. Payload keys `model`, `provider`
//! and `session_id` are filled where missing or null; nothing else in the
//! payload changes.

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;
use serde_json::Value;

use crate::db::{Database, OpencodeCostLink};
use crate::harness_actions_opencode::model_tracker::{CostOrigin, stored_models};
use crate::harness_actions_opencode::step_key::{step_key, step_session, stored_step_key};

/// The version of the repair recorded once it completes.
const VERSION: u32 = 1;
/// Rows per update transaction.
const BATCH: usize = 500;
/// The keys every v1 `turn_cost` payload has.
const V1_KEYS: [&str; 4] = ["reason", "tokens", "cost", "snapshot"];

/// What one pass did. Counts only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CostRepairReport {
    /// v1 cost rows without a `source`.
    pub looked_at: usize,
    /// Rows that had no time and were given one.
    pub dated: usize,
    /// Rows given a `source`, the dated ones included.
    pub linked: usize,
    /// Rows whose model was filled.
    pub modelled: usize,
    /// Rows with no step of their content in the store.
    pub no_match: usize,
    /// Rows with several such steps and no time to pick one.
    pub ambiguous: usize,
    /// Rows whose step another row of the same harness also stands for.
    pub duplicates: usize,
}

/// A row waiting for its step.
struct Wanted {
    harness: usize,
    id: i64,
    timestamp_ms: i64,
    key: [Value; 4],
    /// The session the row names; only its steps can match.
    session: Option<String>,
    /// The payload names a model already.
    has_model: bool,
    /// Each step with the same key.
    matches: Vec<Step>,
}

/// What a row takes from a matching step.
#[derive(Clone)]
struct Step {
    part_id: String,
    time_created: i64,
    message_id: Option<String>,
    session_id: Option<String>,
}

/// The cheap part of a key, to avoid comparing every step with every row.
fn bucket(key: &[Value; 4]) -> String {
    let [_, tokens, cost, snapshot] = key;
    format!(
        "{cost} {snapshot} {} {}",
        tokens.get("input").unwrap_or(&Value::Null),
        tokens.get("output").unwrap_or(&Value::Null)
    )
}

/// Run the repair unless it has completed before. Without a readable store
/// and with rows to repair, no marker is set and the next start tries again.
pub(super) fn run_if_due(db: &Database, store: Option<&Path>) {
    match db.opencode_cost_repair_done(VERSION) {
        Ok(true) => return,
        Ok(false) => {}
        Err(_) => {
            tracing::warn!("opencode cost repair: could not read its marker");
            return;
        }
    }
    let report = match repair(db, store) {
        Ok(r) => r,
        Err(reason) => {
            tracing::warn!(reason, "opencode cost repair not done");
            return;
        }
    };
    tracing::info!(
        looked_at = report.looked_at,
        dated = report.dated,
        linked = report.linked,
        modelled = report.modelled,
        no_match = report.no_match,
        ambiguous = report.ambiguous,
        duplicates = report.duplicates,
        "opencode cost repair finished"
    );
    if db
        .mark_opencode_cost_repair_done(VERSION, crate::review::now_ms())
        .is_err()
    {
        tracing::warn!("opencode cost repair: could not set its marker");
    }
}

/// One pass, whatever the marker says. Errors carry no path or id.
fn repair(db: &Database, store: Option<&Path>) -> Result<CostRepairReport, &'static str> {
    let (mut wanted, mut claimed) = read_rows(db)?;
    let mut report = CostRepairReport {
        looked_at: wanted.len(),
        ..CostRepairReport::default()
    };
    if wanted.is_empty() {
        return Ok(report);
    }
    let store = store.filter(|p| p.is_file()).ok_or("no opencode store")?;
    let conn = skein_harness::opencode::open_read_only(store).map_err(|_| UNREADABLE_STORE)?;
    find_steps(&conn, &mut wanted)?;

    let mut links = Vec::new();
    for row in &wanted {
        let found = match row.matches.as_slice() {
            [] => {
                report.no_match += 1;
                continue;
            }
            [only] => Some(only),
            several => {
                let mut same_time = several
                    .iter()
                    .filter(|s| row.timestamp_ms != 0 && s.time_created == row.timestamp_ms);
                same_time.next().filter(|_| same_time.next().is_none())
            }
        };
        let Some(step) = found else {
            report.ambiguous += 1;
            continue;
        };
        links.push((row, step));
    }
    let links = with_origins(&conn, &links).map_err(|_| UNREADABLE_STORE)?;

    let rows: HashMap<i64, &Wanted> = wanted.iter().map(|r| (r.id, r)).collect();
    for batch in links.chunks(BATCH) {
        let changed = db
            .link_opencode_cost_rows(batch)
            .map_err(|_| "could not update the rows")?;
        report.linked += changed.len();
        for link in &changed {
            let Some(row) = rows.get(&link.id) else {
                continue;
            };
            report.dated += usize::from(row.timestamp_ms == 0 && link.time_created != 0);
            report.modelled += usize::from(!row.has_model && link.model.is_some());
        }
        for link in batch {
            if let Some(row) = rows.get(&link.id)
                && !claimed.insert((row.harness, link.source.clone()))
            {
                report.duplicates += 1;
            }
        }
    }
    Ok(report)
}

/// The updates for the matched rows, their models read one session at a time.
fn with_origins(
    conn: &Connection,
    matched: &[(&Wanted, &Step)],
) -> rusqlite::Result<Vec<OpencodeCostLink>> {
    let mut by_session: HashMap<Option<&str>, Vec<usize>> = HashMap::new();
    for (i, (_, step)) in matched.iter().enumerate() {
        by_session
            .entry(step.session_id.as_deref())
            .or_default()
            .push(i);
    }
    let mut origins: Vec<CostOrigin> = matched.iter().map(|_| CostOrigin::default()).collect();
    for (session, indexes) in by_session {
        let Some(session) = session else {
            continue;
        };
        let models = stored_models(conn, session)?;
        for i in indexes {
            let message = matched[i].1.message_id.as_deref();
            origins[i] = CostOrigin {
                session_id: Some(session.to_owned()),
                model: message
                    .and_then(|id| models.get(id))
                    .cloned()
                    .unwrap_or_default(),
            };
        }
    }
    Ok(matched
        .iter()
        .zip(origins)
        .map(|((row, step), origin)| OpencodeCostLink {
            id: row.id,
            source: step.part_id.clone(),
            time_created: step.time_created,
            model: origin.model.model,
            provider: origin.model.provider,
            session_id: origin.session_id,
        })
        .collect())
}

type Claimed = HashSet<(usize, String)>;

/// The rows to repair, and the sources their harnesses' other rows hold.
/// Its connection is closed on return, before the store is read.
fn read_rows(db: &Database) -> Result<(Vec<Wanted>, Claimed), &'static str> {
    const UNREADABLE: &str = "could not read the database";
    let reader = db.usage_reader().map_err(|_| UNREADABLE)?;
    let mut wanted = Vec::new();
    let mut claimed = Claimed::new();
    let harnesses = reader.harness_ids().map_err(|_| UNREADABLE)?;
    for (harness, (harness_id, _)) in harnesses.iter().enumerate() {
        let before = wanted.len();
        for row in reader
            .unsourced_cost_rows(harness_id)
            .map_err(|_| UNREADABLE)?
        {
            let Ok(payload) = serde_json::from_str::<Value>(&row.payload) else {
                continue;
            };
            if !V1_KEYS.iter().all(|k| payload.get(k).is_some()) {
                continue;
            }
            wanted.push(Wanted {
                harness,
                id: row.id,
                timestamp_ms: row.timestamp_ms,
                key: step_key(&payload),
                session: step_session(&payload).map(str::to_owned),
                has_model: payload.get("model").is_some_and(|m| !m.is_null()),
                matches: Vec::new(),
            });
        }
        if wanted.len() > before {
            let sources = reader.cost_sources(harness_id).map_err(|_| UNREADABLE)?;
            claimed.extend(sources.into_iter().map(|s| (harness, s)));
        }
    }
    Ok((wanted, claimed))
}

const UNREADABLE_STORE: &str = "could not read the opencode store";

/// Collect, for every wanted row, the store's steps with its key (and
/// session). Any read error fails the pass: a skipped step could make a match
/// look unique.
fn find_steps(conn: &Connection, wanted: &mut [Wanted]) -> Result<(), &'static str> {
    let mut by_bucket: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, row) in wanted.iter().enumerate() {
        by_bucket.entry(bucket(&row.key)).or_default().push(i);
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, time_created, data, session_id, message_id FROM part \
             WHERE instr(data, 'step-finish') > 0",
        )
        .map_err(|_| UNREADABLE_STORE)?;
    let mut rows = stmt.query([]).map_err(|_| UNREADABLE_STORE)?;
    while let Some(row) = rows.next().map_err(|_| UNREADABLE_STORE)? {
        let data: String = row.get(2).map_err(|_| UNREADABLE_STORE)?;
        let Some(key) = serde_json::from_str::<Value>(&data)
            .ok()
            .and_then(|part| stored_step_key(&part))
        else {
            continue;
        };
        let Some(candidates) = by_bucket.get(&bucket(&key)) else {
            continue;
        };
        let step = Step {
            part_id: row.get(0).map_err(|_| UNREADABLE_STORE)?,
            time_created: row.get(1).map_err(|_| UNREADABLE_STORE)?,
            session_id: row.get(3).map_err(|_| UNREADABLE_STORE)?,
            message_id: row.get(4).map_err(|_| UNREADABLE_STORE)?,
        };
        for &i in candidates {
            let wants = &wanted[i];
            if wants.key == key && (wants.session.is_none() || wants.session == step.session_id) {
                wanted[i].matches.push(step.clone());
            }
        }
    }
    Ok(())
}
