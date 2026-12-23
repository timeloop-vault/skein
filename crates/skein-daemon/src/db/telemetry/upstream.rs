//! What sits beside the sums and ignores the window: Claude Code's own cost
//! figure per harness, and the harnesses with gaps in their history.

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension};
use skein_proto::telemetry::TelemetryUpstreamCheck;

use super::rows::{self, Scope};
use super::{err, prepare};
use crate::db::usage_rebuild::rebuild_done;
use crate::usage_rebuild::VERSION;

/// The newest row (highest id) with a numeric total, per harness.
const NEWEST: &str = "kind = 'cost_state' AND json_valid(payload) \
    AND json_type(payload, '$.total_cost_usd') IN ('integer', 'real')";

/// The counted calls (synthetic ones are not) and their price, reading the
/// counts as the sums do. Each response once per harness by its unique index,
/// so a plain sum.
fn priced_sql() -> String {
    let [input, created, read, output, w1h, w5m] = [
        "input",
        "cache_creation",
        "cache_read",
        "output",
        "cache_creation_1h",
        "cache_creation_5m",
    ]
    .map(|name| rows::count(&format!("$.usage.{name}")));
    format!(
        "SELECT count(*), total(skein_usd_claude( \
             json_extract(p, '$.model'), {input}, {created}, {read}, {output}, {w1h}, {w5m})) \
         FROM (SELECT payload AS p \
             FROM harness_actions INDEXED BY idx_harness_actions_harness_kind \
             WHERE harness_id = ?1 AND kind = 'api_usage' AND json_valid(payload) \
               AND timestamp_ms > 0 AND timestamp_ms <= ?2 \
               AND json_extract(payload, '$.model') IS NOT '<synthetic>')"
    )
}

pub(super) fn check(
    conn: &Connection,
    scope: &Scope<'_>,
) -> Result<Vec<TelemetryUpstreamCheck>, String> {
    // `max(id)` makes the other columns those of that row.
    let columns = "SELECT harness_id, max(h.id), json_extract(payload, '$.total_cost_usd'), \
                   timestamp_ms FROM";
    let (from, ids) = match scope {
        Scope::Harness(id) => (
            "harness_actions h INDEXED BY idx_harness_actions_harness_kind \
             WHERE harness_id = :scope AND",
            (*id).to_owned(),
        ),
        Scope::Rooms(ids) => (BY_ROOM, ids.clone()),
        Scope::All => (BY_ROOM, rows::all_rooms(conn)?),
    };
    let sql = format!("{columns} {from} {NEWEST} GROUP BY harness_id ORDER BY harness_id");
    let mut stmt = prepare(conn, &sql, &[(":scope", Value::Text(ids))])?;
    let newest = stmt
        .raw_query()
        .mapped(|r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let mut priced = conn.prepare(&priced_sql()).map_err(err)?;
    let mut checks = Vec::new();
    for (harness_id, upstream_usd, as_of_ms) in newest {
        let (calls, priced_usd) = priced
            .query_row((&harness_id, as_of_ms), |r| {
                Ok((r.get::<_, i64>(0)?, r.get(1)?))
            })
            .map_err(err)?;
        // Nothing to compare: a 0 would read as price drift.
        if calls == 0 {
            continue;
        }
        checks.push(TelemetryUpstreamCheck {
            harness_id,
            upstream_usd,
            as_of_ms,
            priced_usd,
        });
    }
    Ok(checks)
}

const BY_ROOM: &str = "json_each(:scope) AS s CROSS JOIN harness_actions h \
    INDEXED BY idx_harness_actions_room_kind ON h.room_id = s.value WHERE";

/// How many harnesses in the scope have known gaps (#343); `None` until the
/// rebuild has checked them.
pub(super) fn incomplete(conn: &Connection, scope: &Scope<'_>) -> Result<Option<u32>, String> {
    // A database no daemon of this version has opened lacks the table.
    let has_table = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'usage_rebuild_state'",
            [],
            |_| Ok(()),
        )
        .optional()
        .map_err(err)?
        .is_some();
    if !has_table || !rebuild_done(conn, VERSION)? {
        return Ok(None);
    }
    let (filter, ids) = scope.filter();
    let sql =
        format!("SELECT count(*) FROM usage_rebuild_harness WHERE incomplete = 1 AND {filter}");
    let params: Vec<(&str, Value)> = ids.into_iter().map(|v| (":scope", v)).collect();
    let mut stmt = prepare(conn, &sql, &params)?;
    let n = stmt
        .raw_query()
        .next()
        .map_err(err)?
        .map(|r| r.get::<_, i64>(0))
        .transpose()
        .map_err(err)?
        .unwrap_or(0);
    Ok(Some(u32::try_from(n).unwrap_or(u32::MAX)))
}
