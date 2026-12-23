//! Scope, window and grouping tests (#344), and the helpers the other
//! telemetry tests use. Days are cut at a fixed +02:00, so the local and the
//! UTC day differ for two hours around midnight.

use serde_json::{Value, json};
use skein_proto::telemetry::{TelemetryGroupBy, TelemetryKey, TelemetryRollup, TelemetryWindow};
use tempfile::TempDir;

use super::window::{first_instant, midnight};
use super::{RollupQuery, Zone};
use crate::db::Database;
use crate::db::test_support::fresh_db;

pub(super) const ZONE: Zone = Zone::Fixed { minutes: 120 };
pub(super) const OPUS: &str = "claude-opus-4-7";

/// Epoch ms of a wall-clock time in [`ZONE`].
pub(super) fn at(y: i64, m: i64, d: i64, hour: i64, min: i64) -> i64 {
    // Days from 1970-01-01 of a Gregorian date.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    ((days * 24 + hour - 2) * 60 + min) * 60_000
}

pub(super) struct Fixture {
    _dir: TempDir,
    pub db: Database,
}

impl Fixture {
    pub fn new() -> Self {
        let (dir, db) = fresh_db();
        Self { _dir: dir, db }
    }

    pub fn add(
        &self,
        (harness, room): (&str, &str),
        ts: i64,
        kind: &str,
        payload: &Value,
        source: Option<&str>,
    ) {
        let id = self
            .db
            .record_harness_action(harness, room, ts, kind, &payload.to_string(), source, None)
            .unwrap();
        assert!(id.is_some(), "the row was ignored");
    }

    /// A Claude response of `input` input tokens.
    pub fn response(&self, who: (&str, &str), ts: i64, source: &str, input: u64) {
        self.add(who, ts, "api_usage", &usage(OPUS, input), Some(source));
    }

    pub fn query(&self, q: &Ask<'_>) -> Result<TelemetryRollup, String> {
        self.db.usage_reader()?.telemetry_rollup(&RollupQuery {
            rooms: q.rooms.as_deref(),
            harness: q.harness,
            window: &q.window,
            group_by: q.group_by,
            now_ms: q.now_ms,
            zone: ZONE,
        })
    }

    pub fn rollup(&self, window: TelemetryWindow) -> TelemetryRollup {
        self.query(&Ask {
            window,
            ..Ask::default()
        })
        .unwrap()
    }

    pub fn grouped(&self, group_by: TelemetryGroupBy) -> TelemetryRollup {
        self.query(&Ask {
            group_by,
            ..Ask::default()
        })
        .unwrap()
    }
}

pub(super) struct Ask<'a> {
    pub rooms: Option<Vec<String>>,
    pub harness: Option<&'a str>,
    pub window: TelemetryWindow,
    pub group_by: TelemetryGroupBy,
    pub now_ms: i64,
}

impl Default for Ask<'_> {
    fn default() -> Self {
        Self {
            rooms: None,
            harness: None,
            window: TelemetryWindow::All,
            group_by: TelemetryGroupBy::Model,
            now_ms: at(2026, 3, 15, 0, 30),
        }
    }
}

pub(super) fn usage(model: &str, input: u64) -> Value {
    json!({"model": model, "usage": {"input": input}})
}

pub(super) fn step(cost: f64, input: u64) -> Value {
    json!({"tokens": {"input": input}, "cost": cost, "reason": "stop"})
}

pub(super) const A: (&str, &str) = ("h1", "r1");
pub(super) const B: (&str, &str) = ("h2", "r2");

/// Responses of 1, 2, 4, ... input tokens at `times`, so a sum names its rows.
fn powers(times: &[i64]) -> Fixture {
    let f = Fixture::new();
    for (i, ts) in times.iter().enumerate() {
        f.response(A, *ts, &format!("m{i}"), 1 << i);
    }
    f
}

#[test]
fn today_and_the_last_days_are_local_calendar_days() {
    let f = powers(&[
        at(2026, 3, 14, 23, 59), // yesterday locally, the same UTC day as now
        at(2026, 3, 15, 0, 0),
        at(2026, 3, 15, 23, 59),
        at(2026, 3, 16, 0, 0),
        at(2026, 3, 9, 0, 0), // 6 days before
        at(2026, 3, 8, 23, 59),
        at(2026, 2, 14, 0, 0), // 29 days before
        at(2026, 2, 13, 23, 59),
    ]);
    let today = f.rollup(TelemetryWindow::Today);
    assert_eq!(today.since_ms, Some(at(2026, 3, 15, 0, 0)));
    assert_eq!(today.until_ms, Some(at(2026, 3, 16, 0, 0)));
    assert_eq!(today.total.tokens.input, 2 + 4);

    let week = f.rollup(TelemetryWindow::Last7Days);
    assert_eq!(week.since_ms, Some(at(2026, 3, 9, 0, 0)));
    assert_eq!(week.until_ms, today.until_ms);
    assert_eq!(week.total.tokens.input, 1 + 2 + 4 + 16);

    let month = f.rollup(TelemetryWindow::Last30Days);
    assert_eq!(month.since_ms, Some(at(2026, 2, 14, 0, 0)));
    assert_eq!(month.total.tokens.input, 1 + 2 + 4 + 16 + 32 + 64);
}

#[test]
fn a_month_ends_at_the_next_local_month() {
    let f = powers(&[
        at(2026, 2, 28, 23, 59),
        at(2026, 3, 1, 0, 0), // still February in UTC
        at(2026, 3, 31, 23, 59),
        at(2026, 4, 1, 0, 0),
    ]);
    let march = f.rollup(TelemetryWindow::Month {
        month: "2026-03".into(),
    });
    assert_eq!(march.since_ms, Some(at(2026, 3, 1, 0, 0)));
    assert_eq!(march.until_ms, Some(at(2026, 4, 1, 0, 0)));
    assert_eq!(march.total.tokens.input, 2 + 4);
    let december = f.rollup(TelemetryWindow::Month {
        month: "2026-12".into(),
    });
    assert_eq!(december.until_ms, Some(at(2027, 1, 1, 0, 0)));
}

#[test]
fn a_range_is_half_open() {
    let f = powers(&[999, 1000, 1999, 2000]);
    let got = f.rollup(TelemetryWindow::Range {
        from_ms: 1000,
        to_ms: 2000,
    });
    assert_eq!(got.total.tokens.input, 2 + 4);
    assert_eq!((got.since_ms, got.until_ms), (Some(1000), Some(2000)));
}

#[test]
fn a_bad_month_or_range_is_refused() {
    let f = Fixture::new();
    // The last one is well formed, but ends past SQLite's last date.
    let months = [
        "2026-13",
        "2026-00",
        "2026-1",
        "26-01",
        "2026-01-01",
        "x",
        "9999-12",
    ];
    let windows = months
        .iter()
        .map(|m| TelemetryWindow::Month {
            month: (*m).to_owned(),
        })
        .chain([
            TelemetryWindow::Range {
                from_ms: 5,
                to_ms: 5,
            },
            TelemetryWindow::Range {
                from_ms: 5,
                to_ms: 4,
            },
        ]);
    for window in windows {
        let got = f.query(&Ask {
            window: window.clone(),
            ..Ask::default()
        });
        assert_eq!(got.unwrap_err(), "invalid_window", "{window:?}");
    }
}

#[test]
fn an_undated_row_counts_in_all_and_only_as_undated_elsewhere() {
    let f = powers(&[0, at(2026, 3, 15, 1, 0), at(2026, 3, 14, 1, 0)]);
    let all = f.grouped(TelemetryGroupBy::Day);
    assert_eq!((all.since_ms, all.until_ms), (None, None));
    assert_eq!(all.total.tokens.input, 7);
    assert_eq!(all.undated.tokens.input, 1);
    let days: Vec<_> = all
        .buckets
        .iter()
        .map(|b| (b.key.clone(), b.totals.tokens.input))
        .collect();
    let day = |d: Option<&str>| TelemetryKey::Day {
        day: d.map(str::to_owned),
    };
    assert_eq!(
        days,
        vec![
            (day(Some("2026-03-14")), 4),
            (day(Some("2026-03-15")), 2),
            (day(None), 1),
        ]
    );

    let today = f.rollup(TelemetryWindow::Today);
    assert_eq!(today.total.tokens.input, 2);
    assert_eq!(today.undated.tokens.input, 1);
    assert_eq!(today.buckets.len(), 1);
    assert_eq!(today.buckets[0].totals.tokens.input, 2);
}

#[test]
fn the_scope_is_a_harness_some_rooms_or_everything() {
    let f = Fixture::new();
    let now = at(2026, 3, 15, 0, 10);
    f.response(A, now, "a", 1);
    f.response(("h3", "r1"), now, "b", 2);
    f.response(B, now, "c", 4);
    f.response(("h4", "r3"), now, "d", 8);
    for window in [TelemetryWindow::All, TelemetryWindow::Today] {
        let ask = |rooms: Option<&[&str]>, harness| {
            f.query(&Ask {
                rooms: rooms.map(|r| r.iter().map(|s| (*s).to_owned()).collect()),
                harness,
                window: window.clone(),
                ..Ask::default()
            })
            .unwrap()
            .total
            .tokens
            .input
        };
        assert_eq!(ask(None, None), 15);
        assert_eq!(ask(None, Some("h1")), 1);
        assert_eq!(ask(Some(&["r1"]), None), 3);
        // Open rooms: whichever list the caller resolved, archived ones left out.
        assert_eq!(ask(Some(&["r1", "r2"]), None), 7);
        assert_eq!(ask(Some(&["r2", "r2"]), None), 4);
        assert_eq!(ask(Some(&[]), None), 0);
    }
}

#[test]
fn buckets_are_ordered_by_cost_then_tokens_then_key() {
    let f = Fixture::new();
    f.add(("h1", "r1"), 1, "turn_cost", &step(1.0, 1), Some("a"));
    f.add(("h2", "r2"), 1, "turn_cost", &step(2.0, 1), Some("b"));
    f.add(("h3", "r3"), 1, "turn_cost", &step(1.0, 9), Some("c"));
    f.add(("h4", "r0"), 1, "turn_cost", &step(1.0, 1), Some("d"));
    let rooms: Vec<_> = f
        .grouped(TelemetryGroupBy::Room)
        .buckets
        .into_iter()
        .map(|b| match b.key {
            TelemetryKey::Room { room_id } => room_id,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(rooms, ["r2", "r3", "r0", "r1"]);
    let harnesses = f.grouped(TelemetryGroupBy::Harness);
    assert_eq!(
        harnesses.buckets[0].key,
        TelemetryKey::Harness {
            harness_id: "h2".into(),
            room_id: "r2".into()
        }
    );
}

#[test]
fn a_subagent_row_counts_to_its_harness_and_splits_out_by_agent() {
    let f = Fixture::new();
    f.response(A, 1, "main", 1);
    let mut sub = usage(OPUS, 2);
    sub["agent_id"] = json!("x1");
    sub["agent_type"] = json!("coder");
    f.add(A, 2, "api_usage", &sub, Some("sub"));
    sub["agent_type"] = Value::Null;
    sub["usage"]["input"] = json!(4);
    f.add(A, 3, "api_usage", &sub, Some("sub2"));

    let harnesses = f.grouped(TelemetryGroupBy::Harness);
    assert_eq!(harnesses.buckets.len(), 1);
    assert_eq!(harnesses.buckets[0].totals.tokens.input, 7);

    let mut agents: Vec<_> = f
        .grouped(TelemetryGroupBy::Agent)
        .buckets
        .into_iter()
        .map(|b| (b.key, b.totals.tokens.input))
        .collect();
    agents.sort();
    let key = |agent: Option<&str>, subagent| TelemetryKey::Agent {
        agent: agent.map(str::to_owned),
        subagent,
    };
    assert_eq!(
        agents,
        vec![
            (key(None, false), 1),
            (key(None, true), 4),
            (key(Some("coder"), true), 2),
        ]
    );
}

#[test]
fn incomplete_harnesses_are_counted_once_the_rebuild_is_done() {
    let f = Fixture::new();
    let ask = |rooms: Option<Vec<String>>, harness| {
        f.query(&Ask {
            rooms,
            harness,
            ..Ask::default()
        })
        .unwrap()
        .incomplete_harnesses
    };
    for (harness_id, room_id, incomplete) in
        [("h1", "r1", true), ("h2", "r2", true), ("h3", "r2", false)]
    {
        f.db.save_usage_rebuild_harness(&crate::db::UsageRebuildHarnessRow {
            harness_id: harness_id.into(),
            room_id: room_id.into(),
            status: crate::db::UsageRebuildStatus::Rebuilt,
            missing_turns: 0,
            incomplete,
            checked_ms: 1,
        })
        .unwrap();
    }
    assert_eq!(ask(None, None), None);
    f.db.mark_usage_rebuild_done(crate::usage_rebuild::VERSION, 1)
        .unwrap();
    assert_eq!(ask(None, None), Some(2));
    assert_eq!(ask(Some(vec!["r2".into()]), None), Some(1));
    assert_eq!(ask(None, Some("h3")), Some(0));
}

#[test]
fn the_hosts_own_day_starts_at_its_local_midnight() {
    let f = Fixture::new();
    let now = at(2026, 3, 15, 12, 0);
    let got =
        f.db.usage_reader()
            .unwrap()
            .telemetry_rollup(&RollupQuery {
                rooms: None,
                harness: None,
                window: &TelemetryWindow::Today,
                group_by: TelemetryGroupBy::Model,
                now_ms: now,
                zone: Zone::Local,
            })
            .unwrap();
    let (since, until) = (got.since_ms.unwrap(), got.until_ms.unwrap());
    assert!(since <= now && now < until);
    let clock = |ms: i64| -> String {
        rusqlite::Connection::open_in_memory()
            .unwrap()
            .query_row(
                "SELECT time(?1, 'unixepoch', 'localtime')",
                [ms / 1000],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(clock(since), "00:00:00");
    assert_eq!(clock(until), "00:00:00");
}

/// In the host's own zone, so it covers its DST days wherever it runs.
#[test]
fn every_local_day_edge_is_the_first_instant_of_its_day() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    let mut days = conn
        .prepare(
            "WITH RECURSIVE d(day) AS (SELECT '2026-01-01' \
             UNION ALL SELECT date(day, '+1 day') FROM d WHERE day < '2027-12-31') \
             SELECT day, date(day, '-1 day') FROM d",
        )
        .unwrap();
    let days = days
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(days.len(), 730);
    let date = |ms: i64| -> String {
        conn.query_row(
            "SELECT date(?1, 'unixepoch', 'localtime')",
            [ms.div_euclid(1000)],
            |r| r.get(0),
        )
        .unwrap()
    };
    for (day, before) in days {
        let edge = midnight(&conn, &day, "+0 day", Zone::Local).unwrap();
        assert_eq!(date(edge), day);
        assert_eq!(date(edge - 1), before, "{day}");
    }
}

#[test]
fn a_midnight_a_dst_change_throws_off_is_moved_an_hour() {
    let (day, before) = ("2026-04-24", "2026-04-23");
    // Skipped: the edge came out on the day before.
    assert_eq!(first_instant(0, day, before, before), 3_600_000);
    // Repeated, and the edge is its second pass.
    assert_eq!(first_instant(0, day, day, day), -3_600_000);
    assert_eq!(first_instant(0, day, day, before), 0);
}
