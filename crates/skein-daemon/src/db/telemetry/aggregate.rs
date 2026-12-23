//! The one aggregation: `SQLite` dedupes, windows, prices and sums; the sums
//! are then folded into the total, the undated part and the buckets, all
//! through the same [`Sum`].

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value;
use rusqlite::{Connection, Row};
use skein_harness::pricing::{self, Pricing};
use skein_proto::telemetry::{
    TelemetryBucket, TelemetryGroupBy, TelemetryKey, TelemetryModel, TelemetryTotals,
};

use super::rows::{self, Scope, count};
use super::window::{Bounds, Zone};
use super::{err, prepare};

pub(super) struct Sums {
    pub total: TelemetryTotals,
    pub undated: TelemetryTotals,
    pub buckets: Vec<TelemetryBucket>,
}

pub(super) fn run(
    conn: &Connection,
    scope: &Scope<'_>,
    window: Option<Bounds>,
    group_by: TelemetryGroupBy,
    zone: Zone,
) -> Result<Sums, String> {
    let bounds = window.map(|w| (w.since, w.until));
    let (candidates, mut params) = rows::candidates(conn, scope, bounds)?;
    if let Some((since, until)) = bounds {
        params.push((":since", Value::Integer(since)));
        params.push((":until", Value::Integer(until)));
    }
    params.push((":zone", Value::Text(zone.to_zone())));
    let sql = sql(&candidates, window.is_some(), group_by);

    let mut total = Sum::default();
    let mut undated = Sum::default();
    let mut buckets: BTreeMap<TelemetryKey, Sum> = BTreeMap::new();
    let mut stmt = prepare(conn, &sql, &params)?;
    let mut found = stmt.raw_query();
    while let Some(row) = found.next().map_err(err)? {
        let is_undated: bool = row.get(0).map_err(err)?;
        let part = Part::read(row).map_err(err)?;
        if is_undated {
            undated.add(&part);
        }
        // Only `all` counts undated usage anywhere else.
        if !is_undated || window.is_none() {
            total.add(&part);
            buckets
                .entry(key(group_by, row, part.model.as_ref()).map_err(err)?)
                .or_default()
                .add(&part);
        }
    }

    let mut buckets: Vec<TelemetryBucket> = buckets
        .into_iter()
        .map(|(key, sum)| TelemetryBucket {
            key,
            totals: sum.into_totals(),
        })
        .collect();
    order(group_by, &mut buckets);
    Ok(Sums {
        total: total.into_totals(),
        undated: undated.into_totals(),
        buckets,
    })
}

/// The winners are rejoined in id order, so the table is read front to back.
///
/// Columns: `undated, model, input, output, cache_read, cache_write,
/// reasoning, cost, calls, turns, unpriced`, then the group's key.
fn sql(candidates: &str, windowed: bool, group_by: TelemetryGroupBy) -> String {
    let in_window = if windowed {
        "AND (ts <= 0 OR (ts >= :since AND ts < :until))"
    } else {
        ""
    };
    // The count of a token kind, from a response or a step.
    let tokens = |response: &str, step: &str| {
        format!(
            "CASE fam WHEN 0 THEN {} WHEN 2 THEN {} ELSE 0 END",
            count(response),
            count(step)
        )
    };
    let input = tokens("$.usage.input", "$.tokens.input");
    let output = tokens("$.usage.output", "$.tokens.output");
    let cache_read = tokens("$.usage.cache_read", "$.tokens.cache.read");
    let created = count("$.usage.cache_creation");
    let w1h = count("$.usage.cache_creation_1h");
    let w5m = count("$.usage.cache_creation_5m");
    let step_write = count("$.tokens.cache.write");
    let reasoning = count("$.tokens.reasoning");
    // The group's key columns, and their positions for `GROUP BY`.
    let (keys, group) = match group_by {
        TelemetryGroupBy::Model => ("", ""),
        TelemetryGroupBy::Day => (
            ", CASE WHEN ts > 0 THEN date(ts / 1000, 'unixepoch', :zone) END",
            ", 12",
        ),
        TelemetryGroupBy::Room => (", room_id", ", 12"),
        TelemetryGroupBy::Harness => (", harness_id, room_id", ", 12, 13"),
        TelemetryGroupBy::Agent => (", sub, CASE WHEN sub THEN agent END", ", 12, 13"),
    };
    format!(
        "WITH cand AS ({candidates}), \
         won AS ( \
             SELECT id, fam FROM ( \
                 SELECT id, ts, fam, row_number() OVER ( \
                     PARTITION BY fam, ident ORDER BY ts <= 0, ts, id) AS rn \
                 FROM cand WHERE fam IS NOT NULL) \
             WHERE rn = 1 {in_window} ORDER BY id), \
         r AS ( \
             SELECT fam, harness_id, room_id, timestamp_ms AS ts, payload AS p \
             FROM won CROSS JOIN harness_actions h ON h.id = won.id), \
         s AS MATERIALIZED ( \
             SELECT fam, harness_id, room_id, ts, \
                 CASE WHEN json_type(p, '$.model') = 'text' \
                     THEN nullif(json_extract(p, '$.model'), '') END AS model, \
                 {input} AS input, {output} AS output, {cache_read} AS cache_read, \
                 CASE fam WHEN 0 THEN {created} ELSE 0 END AS created, \
                 CASE fam WHEN 0 THEN {w1h} ELSE 0 END AS w1h, \
                 CASE fam WHEN 0 THEN {w5m} ELSE 0 END AS w5m, \
                 CASE fam WHEN 2 THEN {step_write} ELSE 0 END AS step_write, \
                 CASE fam WHEN 2 THEN {reasoning} ELSE 0 END AS reasoning, \
                 CASE WHEN fam = 2 AND json_type(p, '$.cost') IN ('integer', 'real') \
                     THEN json_extract(p, '$.cost') END AS reported, \
                 fam = 1 OR (fam = 2 \
                     AND json_extract(p, '$.reason') IS NOT 'tool-calls') AS turn, \
                 json_type(p, '$.agent_id') IS NOT NULL AS sub, \
                 json_extract(p, '$.agent_type') AS agent \
             FROM r WHERE json_valid(p)), \
         c AS MATERIALIZED ( \
             SELECT *, max(created, w1h + w5m) + step_write AS cache_write, \
                 CASE fam \
                     WHEN 0 THEN skein_usd_claude( \
                         model, input, created, cache_read, output, w1h, w5m) \
                     WHEN 2 THEN reported END AS usd \
             FROM s WHERE fam = 2 OR model IS NOT '<synthetic>') \
         SELECT ts <= 0, model, sum(input), sum(output), sum(cache_read), \
             sum(cache_write), sum(reasoning), total(usd), sum(fam <> 1), sum(turn), \
             sum(usd IS NULL AND fam <> 1 \
                 AND input + output + cache_read + cache_write + reasoning > 0){keys} \
         FROM c GROUP BY 1, 2{group}"
    )
}

/// One row of the aggregation.
struct Part {
    /// As the totals name it: the priced id where there is a rate.
    model: Option<TelemetryModel>,
    tokens: [u64; 5],
    cost: f64,
    calls: u64,
    turns: u64,
    unpriced: u64,
}

impl Part {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        let n =
            |i| -> rusqlite::Result<u64> { Ok(u64::try_from(row.get::<_, i64>(i)?).unwrap_or(0)) };
        let model = row.get::<_, Option<String>>(1)?.map(|raw| {
            let short = pricing::short_name(&raw);
            let model = if Pricing::embedded().rate(&raw).is_some() {
                Pricing::normalize(&raw)
            } else {
                raw
            };
            TelemetryModel { model, short }
        });
        Ok(Self {
            model,
            tokens: [n(2)?, n(3)?, n(4)?, n(5)?, n(6)?],
            cost: row.get(7)?,
            calls: n(8)?,
            turns: n(9)?,
            unpriced: n(10)?,
        })
    }
}

#[derive(Default)]
struct Sum {
    totals: TelemetryTotals,
    models: BTreeSet<TelemetryModel>,
}

impl Sum {
    fn add(&mut self, part: &Part) {
        let t = &mut self.totals;
        let [input, output, cache_read, cache_write, reasoning] = part.tokens;
        t.tokens.input += input;
        t.tokens.output += output;
        t.tokens.cache_read += cache_read;
        t.tokens.cache_write += cache_write;
        t.tokens.reasoning += reasoning;
        t.cost_usd += part.cost;
        t.calls += part.calls;
        t.turns += part.turns;
        t.unpriced_calls += part.unpriced;
        if let Some(model) = &part.model {
            self.models.insert(model.clone());
        }
    }

    fn into_totals(self) -> TelemetryTotals {
        TelemetryTotals {
            models: self.models.into_iter().collect(),
            ..self.totals
        }
    }
}

/// The bucket a row belongs to; its key columns start at 11.
fn key(
    group_by: TelemetryGroupBy,
    row: &Row<'_>,
    model: Option<&TelemetryModel>,
) -> rusqlite::Result<TelemetryKey> {
    Ok(match group_by {
        TelemetryGroupBy::Model => TelemetryKey::Model {
            model: model.map(|m| m.model.clone()),
        },
        TelemetryGroupBy::Day => TelemetryKey::Day { day: row.get(11)? },
        TelemetryGroupBy::Room => TelemetryKey::Room {
            room_id: row.get(11)?,
        },
        TelemetryGroupBy::Harness => TelemetryKey::Harness {
            harness_id: row.get(11)?,
            room_id: row.get(12)?,
        },
        TelemetryGroupBy::Agent => {
            let subagent = row.get(11)?;
            TelemetryKey::Agent {
                agent: row.get(12)?,
                subagent,
            }
        }
    })
}

/// Days ascending with the undated one last; anything else by cost, then
/// tokens, highest first, then key.
fn order(group_by: TelemetryGroupBy, buckets: &mut [TelemetryBucket]) {
    if group_by == TelemetryGroupBy::Day {
        let day = |b: &TelemetryBucket| match &b.key {
            TelemetryKey::Day { day } => (day.is_none(), day.clone()),
            _ => (true, None),
        };
        buckets.sort_by_key(day);
        return;
    }
    let tokens = |b: &TelemetryBucket| {
        let t = b.totals.tokens;
        t.input + t.output + t.cache_read + t.cache_write + t.reasoning
    };
    buckets.sort_by(|a, b| {
        b.totals
            .cost_usd
            .total_cmp(&a.totals.cost_usd)
            .then_with(|| tokens(b).cmp(&tokens(a)))
            .then_with(|| a.key.cmp(&b.key))
    });
}
