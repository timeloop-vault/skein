use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;

fn golden<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, expected: &Value) {
    assert_eq!(&serde_json::to_value(value).unwrap(), expected);
    assert_eq!(
        &serde_json::from_value::<T>(expected.clone()).unwrap(),
        value
    );
}

#[test]
fn every_scope_is_pinned() {
    golden(
        &TelemetryScope::Harness {
            harness_id: "h".into(),
        },
        &json!({"type": "harness", "harnessId": "h"}),
    );
    golden(
        &TelemetryScope::Room {
            room_id: "r".into(),
        },
        &json!({"type": "room", "roomId": "r"}),
    );
    golden(&TelemetryScope::OpenRooms, &json!({"type": "openRooms"}));
    golden(&TelemetryScope::AllRooms, &json!({"type": "allRooms"}));
}

#[test]
fn every_window_is_pinned() {
    golden(&TelemetryWindow::Today, &json!({"type": "today"}));
    golden(&TelemetryWindow::Last7Days, &json!({"type": "last7Days"}));
    golden(&TelemetryWindow::Last30Days, &json!({"type": "last30Days"}));
    golden(
        &TelemetryWindow::Month {
            month: "2026-12".into(),
        },
        &json!({"type": "month", "month": "2026-12"}),
    );
    golden(&TelemetryWindow::All, &json!({"type": "all"}));
    golden(
        &TelemetryWindow::Range {
            from_ms: 1,
            to_ms: 2,
        },
        &json!({"type": "range", "fromMs": 1, "toMs": 2}),
    );
}

#[test]
fn every_group_by_is_pinned() {
    for (value, name) in [
        (TelemetryGroupBy::Model, "model"),
        (TelemetryGroupBy::Day, "day"),
        (TelemetryGroupBy::Room, "room"),
        (TelemetryGroupBy::Harness, "harness"),
        (TelemetryGroupBy::Agent, "agent"),
    ] {
        golden(&value, &json!(name));
    }
}

#[test]
fn every_key_is_pinned() {
    golden(
        &TelemetryKey::Model {
            model: Some("m".into()),
        },
        &json!({"type": "model", "model": "m"}),
    );
    golden(
        &TelemetryKey::Model { model: None },
        &json!({"type": "model", "model": null}),
    );
    golden(
        &TelemetryKey::Day {
            day: Some("2026-12-23".into()),
        },
        &json!({"type": "day", "day": "2026-12-23"}),
    );
    golden(
        &TelemetryKey::Day { day: None },
        &json!({"type": "day", "day": null}),
    );
    golden(
        &TelemetryKey::Room {
            room_id: "r".into(),
        },
        &json!({"type": "room", "roomId": "r"}),
    );
    golden(
        &TelemetryKey::Harness {
            harness_id: "h".into(),
            room_id: "r".into(),
        },
        &json!({"type": "harness", "harnessId": "h", "roomId": "r"}),
    );
    golden(
        &TelemetryKey::Agent {
            agent: Some("coder".into()),
            subagent: true,
        },
        &json!({"type": "agent", "agent": "coder", "subagent": true}),
    );
    golden(
        &TelemetryKey::Agent {
            agent: None,
            subagent: false,
        },
        &json!({"type": "agent", "agent": null, "subagent": false}),
    );
}

fn totals() -> TelemetryTotals {
    TelemetryTotals {
        tokens: TelemetryTokens {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
            reasoning: 5,
        },
        cost_usd: 1.5,
        calls: 6,
        turns: 7,
        unpriced_calls: 8,
        models: vec![TelemetryModel {
            model: "claude-opus-4-7".into(),
            short: "opus 4.7".into(),
        }],
    }
}

fn totals_json() -> Value {
    json!({
        "tokens": {"input": 1, "output": 2, "cacheRead": 3, "cacheWrite": 4, "reasoning": 5},
        "costUsd": 1.5,
        "calls": 6,
        "turns": 7,
        "unpricedCalls": 8,
        "models": [{"model": "claude-opus-4-7", "short": "opus 4.7"}],
    })
}

#[test]
fn a_full_rollup_flattens_the_bucket_totals() {
    let rollup = TelemetryRollup {
        since_ms: Some(10),
        until_ms: Some(20),
        total: totals(),
        buckets: vec![TelemetryBucket {
            key: TelemetryKey::Room {
                room_id: "r".into(),
            },
            totals: totals(),
        }],
        undated: totals(),
        incomplete_harnesses: Some(2),
        upstream: vec![TelemetryUpstreamCheck {
            harness_id: "h".into(),
            upstream_usd: 2.5,
            as_of_ms: 15,
            priced_usd: 2.25,
        }],
    };
    let mut bucket = totals_json();
    bucket["key"] = json!({"type": "room", "roomId": "r"});
    golden(
        &rollup,
        &json!({
            "sinceMs": 10,
            "untilMs": 20,
            "total": totals_json(),
            "buckets": [bucket],
            "undated": totals_json(),
            "incompleteHarnesses": 2,
            "upstream": [{"harnessId": "h", "upstreamUsd": 2.5, "asOfMs": 15,
                "pricedUsd": 2.25}],
        }),
    );
}

#[test]
fn absent_optional_fields_are_left_out() {
    let rollup = TelemetryRollup {
        since_ms: None,
        until_ms: None,
        total: TelemetryTotals::default(),
        buckets: vec![],
        undated: TelemetryTotals::default(),
        incomplete_harnesses: None,
        upstream: vec![],
    };
    let empty = json!({
        "tokens": {"input": 0, "output": 0, "cacheRead": 0, "cacheWrite": 0, "reasoning": 0},
        "costUsd": 0.0,
        "calls": 0,
        "turns": 0,
        "unpricedCalls": 0,
        "models": [],
    });
    golden(
        &rollup,
        &json!({"total": empty.clone(), "buckets": [], "undated": empty, "upstream": []}),
    );
}
