//! Diagnostic probe (#344), not a regression test: times the roll-up over a
//! COPY of a real database and prints aggregate numbers only, no ids.
//!
//! Set `SKEIN_TELEMETRY_DB` to the copy. It is opened read-only.

#![allow(clippy::print_stdout)]

use std::path::PathBuf;
use std::time::Instant;

use skein_proto::telemetry::{TelemetryGroupBy, TelemetryRollup, TelemetryWindow};

use super::{RollupQuery, Zone};
use crate::db::UsageReader;

/// A label, the rooms and the harness.
type Scope<'a> = (&'a str, Option<&'a [String]>, Option<&'a str>);

#[test]
#[ignore = "diagnostic: set SKEIN_TELEMETRY_DB"]
fn telemetry_probe() {
    let Ok(path) = std::env::var("SKEIN_TELEMETRY_DB") else {
        println!("SKEIN_TELEMETRY_DB not set; nothing to probe");
        return;
    };
    let reader = UsageReader::open(&PathBuf::from(path)).unwrap();
    let one = |sql: &str| -> String { reader.conn.query_row(sql, [], |r| r.get(0)).unwrap() };
    let room = one("SELECT room_id FROM harness_actions GROUP BY room_id \
                    ORDER BY count(*) DESC LIMIT 1");
    let harness = one(
        "SELECT harness_id FROM harness_actions GROUP BY harness_id \
                       ORDER BY count(*) DESC LIMIT 1",
    );
    // "Today" is the newest row's day: a copy goes stale.
    let now_ms: i64 = reader
        .conn
        .query_row("SELECT max(timestamp_ms) FROM harness_actions", [], |r| {
            r.get(0)
        })
        .unwrap();
    // Open-like: every second room.
    let open: Vec<String> = {
        let mut stmt = reader
            .conn
            .prepare("SELECT DISTINCT room_id FROM harness_actions ORDER BY room_id")
            .unwrap();
        let ids = stmt.query_map([], |r| r.get(0)).unwrap();
        ids.map(Result::unwrap).step_by(2).collect()
    };
    let big = vec![room];

    let run = |label: &str,
               rooms: Option<&[String]>,
               harness: Option<&str>,
               window: TelemetryWindow,
               group_by: TelemetryGroupBy|
     -> TelemetryRollup {
        let started = Instant::now();
        let got = reader
            .telemetry_rollup(&RollupQuery {
                rooms,
                harness,
                window: &window,
                group_by,
                now_ms,
                zone: Zone::Local,
            })
            .unwrap();
        let t = &got.total;
        println!(
            "{label:<28} {:>8.3}s calls={} turns={} usd={:.0} unpriced={} buckets={} \
             undated_calls={} upstream={}",
            started.elapsed().as_secs_f64(),
            t.calls,
            t.turns,
            t.cost_usd,
            t.unpriced_calls,
            got.buckets.len(),
            got.undated.calls,
            got.upstream.len(),
        );
        got
    };
    let scopes: [Scope<'_>; 4] = [
        ("all", None, None),
        ("open-like", Some(&open), None),
        ("biggest room", Some(&big), None),
        ("biggest harness", None, Some(&harness)),
    ];
    let windows = [
        ("today", TelemetryWindow::Today),
        ("30d", TelemetryWindow::Last30Days),
        ("all", TelemetryWindow::All),
    ];
    for (scope, rooms, harness) in &scopes {
        for (name, window) in &windows {
            run(
                &format!("{scope} x {name}"),
                *rooms,
                *harness,
                window.clone(),
                TelemetryGroupBy::Model,
            );
        }
    }
    let mut upstream = Vec::new();
    for group_by in [
        TelemetryGroupBy::Model,
        TelemetryGroupBy::Day,
        TelemetryGroupBy::Room,
        TelemetryGroupBy::Harness,
        TelemetryGroupBy::Agent,
    ] {
        upstream = run(
            &format!("all x all by {group_by:?}"),
            None,
            None,
            TelemetryWindow::All,
            group_by,
        )
        .upstream;
    }
    let mut ratios: Vec<f64> = upstream
        .iter()
        .filter(|u| u.upstream_usd > 0.0)
        .map(|u| u.priced_usd / u.upstream_usd)
        .collect();
    ratios.sort_by(f64::total_cmp);
    let shown: Vec<String> = ratios.iter().map(|r| format!("{r:.2}")).collect();
    println!(
        "upstream: {} harnesses; priced/upstream {shown:?}",
        upstream.len()
    );
}
