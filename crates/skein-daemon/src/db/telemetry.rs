//! The telemetry roll-up (#344): one query over the `api_usage` and
//! `turn_cost` rows of `harness_actions`, run on the read-only
//! [`UsageReader`] so it never holds the daemon's one connection lock. The
//! contract of the result is in `skein_proto::telemetry`.
//!
//! - A row is one of three families, told apart by its payload: a Claude API
//!   response (`api_usage`; tokens, cost, calls), a Claude end-of-turn marker
//!   (`turn_cost` with `usage`; turns only) or an opencode / Hermes step
//!   (`turn_cost` with `tokens`; the cost it reported itself).
//! - Each identity counts once within the asked scope: `source` for a
//!   response and a step, `request_id` for a turn. Hermes rows share one
//!   `source`, so each counts. Of duplicates the dated, earliest, lowest-id
//!   row wins.
//! - Duplicates are removed before the window applies. A windowed query ranks
//!   the rows up to one day past each side of the window, plus the undated
//!   ones; an undated row with a dated twin further off is left out, so
//!   `undated` holds what `all` would call undated.

mod aggregate;
mod price;
mod rows;
mod upstream;
mod window;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_probe;
#[cfg(test)]
mod tests_rows;

use rusqlite::types::Value;
use rusqlite::{Connection, Statement};
use skein_proto::telemetry::{TelemetryGroupBy, TelemetryRollup, TelemetryWindow};

use super::UsageReader;
pub use window::Zone;

/// What to roll up, with the scope already resolved to ids.
#[derive(Debug, Clone, Copy)]
pub struct RollupQuery<'a> {
    /// The rooms in scope; `None` is all rooms. Ignored with `harness`.
    pub rooms: Option<&'a [String]>,
    /// One harness only.
    pub harness: Option<&'a str>,
    pub window: &'a TelemetryWindow,
    pub group_by: TelemetryGroupBy,
    /// "Now", epoch ms: what the relative windows count from.
    pub now_ms: i64,
    /// The time zone days and months are cut in.
    pub zone: Zone,
}

impl UsageReader {
    /// The usage of a scope in a window, grouped one way. All reads see one
    /// snapshot.
    pub fn telemetry_rollup(&self, q: &RollupQuery<'_>) -> Result<TelemetryRollup, String> {
        price::register(&self.conn)?;
        // Deferred, never committed: it only pins the snapshot.
        let tx = self.conn.unchecked_transaction().map_err(err)?;
        let window = window::resolve(&tx, q.window, q.now_ms, q.zone)?;
        let scope = rows::Scope::of(q.harness, q.rooms);
        let sums = aggregate::run(&tx, &scope, window, q.group_by, q.zone)?;
        Ok(TelemetryRollup {
            since_ms: window.map(|w| w.since),
            until_ms: window.map(|w| w.until),
            total: sums.total,
            buckets: sums.buckets,
            undated: sums.undated,
            incomplete_harnesses: upstream::incomplete(&tx, &scope)?,
            upstream: upstream::check(&tx, &scope)?,
        })
    }
}

#[allow(clippy::needless_pass_by_value, reason = "used as `map_err(err)`")]
fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Prepares `sql` and binds those of `params` it names.
fn prepare<'c>(
    conn: &'c Connection,
    sql: &str,
    params: &[(&str, Value)],
) -> Result<Statement<'c>, String> {
    let mut stmt = conn.prepare(sql).map_err(err)?;
    for (name, value) in params {
        if let Some(index) = stmt.parameter_index(name).map_err(err)? {
            stmt.raw_bind_parameter(index, value).map_err(err)?;
        }
    }
    Ok(stmt)
}
