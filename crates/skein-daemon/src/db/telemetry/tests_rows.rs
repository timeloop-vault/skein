//! How rows are read, priced and deduped (#344).

use serde_json::{Value, json};
use skein_harness::claude::Usage;
use skein_harness::pricing::Pricing;
use skein_proto::telemetry::{
    TelemetryGroupBy, TelemetryKey, TelemetryModel, TelemetryTotals, TelemetryWindow,
};

use super::tests::{A, Ask, B, Fixture, OPUS, at, step, usage};
use crate::harness_actions_hermes::SOURCE;

fn usd(model: &str, u: &Usage) -> f64 {
    Pricing::embedded().usd_claude(model, u).unwrap()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}

#[test]
fn a_response_is_priced_from_its_usage() {
    let f = Fixture::new();
    let payload = json!({"model": "claude-opus-4-7-20260101", "usage": {
        "input": 10, "output": 20, "cache_read": 30, "cache_creation": 40,
        "cache_creation_1h": 15, "cache_creation_5m": 25}});
    f.add(A, 1, "api_usage", &payload, Some("m1"));
    f.response(A, 2, "m2", 1);
    let got = f.grouped(TelemetryGroupBy::Model);
    let t = got.total.tokens;
    assert_eq!(
        (t.input, t.output, t.cache_read, t.cache_write, t.reasoning),
        (11, 20, 30, 40, 0)
    );
    let priced = usd(
        OPUS,
        &Usage {
            input: 10,
            output: 20,
            cache_read: 30,
            cache_creation: 40,
            cache_creation_1h: 15,
            cache_creation_5m: 25,
            ..Usage::default()
        },
    ) + usd(
        OPUS,
        &Usage {
            input: 1,
            ..Usage::default()
        },
    );
    close(got.total.cost_usd, priced);
    assert_eq!((got.total.calls, got.total.turns), (2, 0));
    // The dated snapshot and the plain id are one model and one bucket.
    assert_eq!(
        got.total.models,
        [TelemetryModel {
            model: OPUS.into(),
            short: "opus 4.7".into()
        }]
    );
    assert_eq!(got.buckets.len(), 1);
}

#[test]
fn the_long_context_tier_is_priced_per_request() {
    let pricing = Pricing::embedded();
    let (model, above) = pricing
        .models
        .iter()
        .find_map(|(m, r)| r.long_context.map(|l| (m.clone(), l.above)))
        .expect("a model with a long-context tier");
    let f = Fixture::new();
    // Each is under the threshold; their sum is over it.
    for source in ["a", "b"] {
        f.add(A, 1, "api_usage", &usage(&model, above), Some(source));
    }
    f.add(A, 1, "api_usage", &usage(&model, above + 1), Some("c"));
    let one = |input| {
        usd(
            &model,
            &Usage {
                input,
                ..Usage::default()
            },
        )
    };
    close(
        f.rollup(TelemetryWindow::All).total.cost_usd,
        2.0 * one(above) + one(above + 1),
    );
}

#[test]
fn an_unknown_model_and_a_missing_cost_are_flagged_and_cost_nothing() {
    let f = Fixture::new();
    f.add(A, 1, "api_usage", &usage("mystery-1", 5), Some("m1"));
    f.add(A, 1, "api_usage", &usage("mystery-1", 0), Some("m2"));
    let no_cost = json!({"tokens": {"input": 3}, "cost": null, "reason": "stop"});
    f.add(B, 1, "turn_cost", &no_cost, Some("s1"));
    let text_cost = json!({"tokens": {"input": 3}, "cost": "1.0", "reason": "stop"});
    f.add(B, 1, "turn_cost", &text_cost, Some("s2"));
    let got = f.grouped(TelemetryGroupBy::Model);
    close(got.total.cost_usd, 0.0);
    assert_eq!(got.total.unpriced_calls, 3);
    assert_eq!((got.total.calls, got.total.tokens.input), (4, 11));
    let keys: Vec<_> = got.buckets.iter().map(|b| b.key.clone()).collect();
    assert!(keys.contains(&TelemetryKey::Model { model: None }));
    let unnamed = got
        .buckets
        .iter()
        .find(|b| b.key == TelemetryKey::Model { model: None })
        .unwrap();
    assert_eq!(unnamed.totals.models, []);
    assert_eq!(
        got.total.models,
        [TelemetryModel {
            model: "mystery-1".into(),
            short: "mystery-1".into()
        }]
    );
}

#[test]
fn a_step_keeps_its_own_cost_and_reasoning() {
    let f = Fixture::new();
    let payload = json!({"model": OPUS, "reason": "tool-calls", "cost": 0.25, "tokens":
        {"input": 1000, "output": 2, "reasoning": 3, "cache": {"read": 4, "write": 5}}});
    f.add(A, 1, "turn_cost", &payload, Some("s1"));
    f.add(A, 2, "turn_cost", &step(1.0, 1), Some("s2"));
    let got = f.rollup(TelemetryWindow::All).total;
    close(got.cost_usd, 1.25);
    let t = got.tokens;
    assert_eq!(
        (t.input, t.output, t.cache_read, t.cache_write, t.reasoning),
        (1001, 2, 4, 5, 3)
    );
    assert_eq!((got.calls, got.turns, got.unpriced_calls), (2, 1, 0));
}

#[test]
fn a_duplicated_step_counts_once_even_across_harnesses() {
    let f = Fixture::new();
    f.add(A, 0, "turn_cost", &step(1.0, 1), Some("s1"));
    f.add(A, 50, "turn_cost", &step(1.0, 1), Some("s1"));
    f.add(B, 40, "turn_cost", &step(1.0, 1), Some("s1"));
    // No source: the row itself, and never mistaken for a source of "1".
    f.add(A, 60, "turn_cost", &step(1.0, 1), None);
    f.add(A, 60, "turn_cost", &step(1.0, 1), Some("1"));
    let got = f.grouped(TelemetryGroupBy::Harness);
    assert_eq!(got.total.calls, 3);
    close(got.total.cost_usd, 3.0);
    // The dated, earliest one won: h2's, and it is not undated.
    assert_eq!(got.undated.calls, 0);
    let h2 = got
        .buckets
        .iter()
        .find(|b| matches!(&b.key, TelemetryKey::Harness { harness_id, .. } if harness_id == "h2"))
        .unwrap();
    assert_eq!(h2.totals.calls, 1);
}

#[test]
fn a_pair_straddling_midnight_counts_on_the_earlier_day_only() {
    let f = Fixture::new();
    f.add(
        A,
        at(2026, 3, 14, 23, 59),
        "turn_cost",
        &step(1.0, 1),
        Some("s"),
    );
    f.add(
        B,
        at(2026, 3, 15, 0, 1),
        "turn_cost",
        &step(1.0, 1),
        Some("s"),
    );
    f.add(A, 0, "turn_cost", &step(1.0, 1), Some("s"));
    let today = f.rollup(TelemetryWindow::Today);
    assert_eq!((today.total.calls, today.undated.calls), (0, 0));
    let days = f.grouped(TelemetryGroupBy::Day);
    assert_eq!(days.total.calls, 1);
    assert_eq!(
        days.buckets[0].key,
        TelemetryKey::Day {
            day: Some("2026-03-14".into())
        }
    );
}

#[test]
fn an_undated_row_with_a_twin_outside_the_window_is_not_undated() {
    let f = Fixture::new();
    f.add(A, 0, "turn_cost", &step(1.0, 1), Some("s"));
    f.add(
        B,
        at(2026, 3, 5, 12, 0),
        "turn_cost",
        &step(1.0, 1),
        Some("s"),
    );
    let today = f.rollup(TelemetryWindow::Today);
    assert_eq!((today.total.calls, today.undated.calls), (0, 0));
    let all = f.rollup(TelemetryWindow::All);
    assert_eq!((all.total.calls, all.undated.calls), (1, 0));
    // The twin is outside this scope, so here the row is undated.
    let alone = f
        .query(&Ask {
            harness: Some("h1"),
            window: TelemetryWindow::Today,
            ..Ask::default()
        })
        .unwrap();
    assert_eq!(alone.undated.calls, 1);
}

#[test]
fn an_absurd_token_count_is_clamped() {
    let f = Fixture::new();
    let absurd = json!({"model": OPUS, "usage": {"input": 1e300}});
    f.add(A, 1, "api_usage", &absurd, Some("m1"));
    f.response(A, 2, "m2", 5);
    f.add(A, 3, "cost_state", &json!({"total_cost_usd": 1.0}), None);
    let got = f.rollup(TelemetryWindow::All);
    assert_eq!(got.total.tokens.input, 1_000_000_000_000 + 5);
    close(got.upstream[0].priced_usd, got.total.cost_usd);
}

#[test]
fn hermes_rows_share_a_source_and_all_count() {
    let f = Fixture::new();
    for ts in [1, 2, 3] {
        f.add(A, ts, "turn_cost", &step(0.5, 1), Some(SOURCE));
    }
    let got = f.rollup(TelemetryWindow::All).total;
    assert_eq!((got.calls, got.turns), (3, 3));
    close(got.cost_usd, 1.5);
}

#[test]
fn a_claude_turn_counts_once_per_request_and_never_costs() {
    let f = Fixture::new();
    let turn = |request: Value| json!({"model": OPUS, "usage": {"input_tokens": 100}, "request_id": request});
    f.add(A, 1, "turn_cost", &turn(json!("q1")), Some("u1"));
    f.add(A, 2, "turn_cost", &turn(json!("q1")), Some("u2"));
    // No request id: the source, then the row.
    f.add(A, 3, "turn_cost", &turn(Value::Null), Some("u3"));
    f.add(A, 4, "turn_cost", &turn(Value::Null), Some("u3"));
    f.add(A, 5, "turn_cost", &turn(Value::Null), None);
    // A response whose id equals a request id is another thing.
    f.response(A, 6, "q1", 7);
    let got = f.rollup(TelemetryWindow::All).total;
    assert_eq!((got.turns, got.calls, got.tokens.input), (3, 1, 7));
    close(
        got.cost_usd,
        usd(
            OPUS,
            &Usage {
                input: 7,
                ..Usage::default()
            },
        ),
    );
}

#[test]
fn synthetic_rows_are_skipped() {
    let f = Fixture::new();
    f.add(A, 1, "api_usage", &usage("<synthetic>", 5), Some("m1"));
    let turn = json!({"model": "<synthetic>", "usage": {}, "request_id": null});
    f.add(A, 1, "turn_cost", &turn, Some("u1"));
    let got = f.grouped(TelemetryGroupBy::Model);
    assert_eq!(got.total, TelemetryTotals::default());
    assert_eq!(got.buckets, []);
}

#[test]
fn upstream_is_the_newest_total_beside_the_price_up_to_then() {
    let f = Fixture::new();
    let state = |usd: Value| json!({"total_cost_usd": usd});
    f.response(A, 100, "m1", 1000);
    f.response(A, 0, "m0", 1000);
    f.response(A, 300, "m2", 1000);
    f.add(A, 150, "cost_state", &state(json!(9.0)), None);
    f.add(A, 200, "cost_state", &state(json!(2)), None);
    f.add(A, 250, "cost_state", &state(Value::Null), None);
    f.add(B, 50, "cost_state", &state(json!(1.5)), None);
    let priced = usd(
        OPUS,
        &Usage {
            input: 1000,
            ..Usage::default()
        },
    );
    let ask = |rooms: Option<Vec<String>>, harness| {
        f.query(&Ask {
            rooms,
            harness,
            window: TelemetryWindow::Today,
            ..Ask::default()
        })
        .unwrap()
        .upstream
    };
    for got in [ask(None, Some("h1")), ask(Some(vec!["r1".into()]), None)] {
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].harness_id.as_str(), got[0].as_of_ms), ("h1", 200));
        close(got[0].upstream_usd, 2.0);
        close(got[0].priced_usd, priced);
    }
    // B reported a total but has no call to set beside it.
    assert_eq!(ask(None, None).len(), 1);
}

#[test]
fn upstream_leaves_out_a_harness_with_no_counted_call_up_to_then() {
    let f = Fixture::new();
    let state = json!({"total_cost_usd": 1.0});
    // No call at all.
    f.add(("h1", "r1"), 100, "cost_state", &state, None);
    // Only a later call, an undated one and a synthetic one.
    let who = ("h2", "r1");
    f.response(who, 101, "late", 1000);
    f.response(who, 0, "undated", 1000);
    f.add(who, 50, "api_usage", &usage("<synthetic>", 5), Some("syn"));
    f.add(who, 100, "cost_state", &state, None);
    assert_eq!(f.rollup(TelemetryWindow::All).upstream, []);
    // A call at the very time of the report counts.
    f.response(who, 100, "m1", 1000);
    let got = f.rollup(TelemetryWindow::All).upstream;
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].harness_id, "h2");
}
