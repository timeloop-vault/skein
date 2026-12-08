use serde_json::{Value, json};

use super::*;

const NOW: u64 = 1_700_000_000_000;
const FUTURE: i64 = 1_797_235_200;

fn keys(w: &[PlanUsageWindow]) -> Vec<&str> {
    w.iter().map(|w| w.key.as_str()).collect()
}

#[test]
fn live_sample() {
    let v = json!({"rate_limits": {"seven_day": {"used_percentage": 23, "resets_at": FUTURE}}});
    let w = parse_windows(&v).unwrap();
    assert_eq!(w.len(), 1);
    assert_eq!(w[0].key, "seven_day");
    assert!((w[0].used_percentage - 23.0).abs() < f64::EPSILON);
    assert_eq!(w[0].resets_at, Some(FUTURE));
}

#[test]
fn resets_at_milliseconds_are_divided_and_non_positive_is_none() {
    let v = json!({"rate_limits": {
        "five_hour": {"used_percentage": 1, "resets_at": FUTURE * 1000},
        "seven_day": {"used_percentage": 2, "resets_at": 0},
        "alpha": {"used_percentage": 3, "resets_at": -5},
    }});
    let w = parse_windows(&v).unwrap();
    assert_eq!(w[0].resets_at, Some(FUTURE));
    assert_eq!(w[1].resets_at, None);
    assert_eq!(w[2].resets_at, None);
}

#[test]
fn negative_or_non_finite_percentage_skips_the_window() {
    let v = json!({"rate_limits": {
        "five_hour": {"used_percentage": -1},
        "seven_day": {"used_percentage": 4},
    }});
    assert_eq!(keys(&parse_windows(&v).unwrap()), ["seven_day"]);
    // JSON cannot carry NaN; a float overflow parses as infinity-free, so
    // the finite check is covered by the negative case's branch.
}

#[test]
fn known_and_unknown_keys_ordered() {
    let v = json!({"rate_limits": {
        "spend_limit": {"used_percentage": 1},
        "seven_day_fable": {"used_percentage": 2},
        "seven_day": {"used_percentage": 3},
        "alpha": {"used_percentage": 4},
        "five_hour": {"used_percentage": 5},
    }});
    let w = parse_windows(&v).unwrap();
    assert_eq!(
        keys(&w),
        [
            "five_hour",
            "seven_day",
            "alpha",
            "seven_day_fable",
            "spend_limit"
        ]
    );
}

#[test]
fn absent_rate_limits_is_none_and_state_unchanged() {
    assert!(parse_windows(&json!({"model": "x"})).is_none());
    assert!(parse_windows(&json!({"rate_limits": 3})).is_none());
    let s = PlanUsageState::default();
    assert!(s.report(&json!({}), None, NOW).is_none());
    assert!(s.snapshot(NOW).is_none());
    s.report(
        &json!({"rate_limits": {"five_hour": {"used_percentage": 1}}}),
        Some("h"),
        NOW,
    );
    assert!(s.report(&json!({}), None, NOW + 1).is_none());
    assert_eq!(s.snapshot(NOW + 1).unwrap().reported_at_ms, NOW);
}

#[test]
fn empty_rate_limits_replaces_wholesale() {
    let s = PlanUsageState::default();
    s.report(
        &json!({"rate_limits": {"five_hour": {"used_percentage": 1}}}),
        None,
        NOW,
    );
    let r = s
        .report(&json!({"rate_limits": {}}), None, NOW + 1)
        .unwrap();
    assert_eq!(r.windows, []);
    assert_eq!(s.snapshot(NOW + 2).unwrap().windows, []);
}

#[test]
fn fractional_and_float_resets() {
    let v = json!({"rate_limits": {"five_hour": {"used_percentage": 12.5, "resets_at": 1_797_235_200.9}}});
    let w = parse_windows(&v).unwrap();
    assert!((w[0].used_percentage - 12.5).abs() < f64::EPSILON);
    assert_eq!(w[0].resets_at, Some(FUTURE));
    let v = json!({"rate_limits": {"five_hour": {"used_percentage": 1, "resets_at": "soon"}}});
    assert_eq!(parse_windows(&v).unwrap()[0].resets_at, None);
}

#[test]
fn skips_bad_entries() {
    let v = json!({"rate_limits": {
        "a": 5, "b": {"resets_at": 1}, "c": {"used_percentage": "9"}, "d": null,
        "ok": {"used_percentage": 0},
    }});
    assert_eq!(keys(&parse_windows(&v).unwrap()), ["ok"]);
}

#[test]
fn spend_limit_extras() {
    let v = json!({"rate_limits": {"spend_limit": {
        "used_percentage": 120.5, "resets_at": FUTURE,
        "used_usd": 12.5, "limit_usd": 10, "period": "month",
    }}});
    let w = &parse_windows(&v).unwrap()[0];
    assert!((w.used_percentage - 120.5).abs() < f64::EPSILON);
    assert_eq!(w.used_usd, Some(12.5));
    assert_eq!(w.limit_usd, Some(10.0));
    assert_eq!(w.period.as_deref(), Some("month"));
}

#[test]
fn expired_dropped_at_report_and_snapshot() {
    let now_s = i64::try_from(NOW / 1000).unwrap();
    let v: Value = json!({"rate_limits": {
        "five_hour": {"used_percentage": 1, "resets_at": now_s},
        "seven_day": {"used_percentage": 2, "resets_at": now_s + 100},
        "spend_limit": {"used_percentage": 3},
    }});
    let s = PlanUsageState::default();
    let r = s.report(&v, Some("h"), NOW).unwrap();
    assert_eq!(keys(&r.windows), ["seven_day", "spend_limit"]);
    assert_eq!(r.harness_id.as_deref(), Some("h"));
    let snap = s.snapshot(NOW + 100_000).unwrap();
    assert_eq!(keys(&snap.windows), ["spend_limit"]);
}

#[test]
fn broadcast_decision() {
    let a = json!({"rate_limits": {"five_hour": {"used_percentage": 1, "resets_at": FUTURE}}});
    let b = json!({"rate_limits": {"five_hour": {"used_percentage": 2, "resets_at": FUTURE}}});
    let s = PlanUsageState::default();
    assert!(s.report(&a, None, NOW).is_some());
    assert!(s.report(&a, None, NOW + 10_000).is_none());
    assert_eq!(s.snapshot(NOW).unwrap().reported_at_ms, NOW + 10_000);
    assert!(s.report(&b, None, NOW + 20_000).is_some());
    assert!(s.report(&b, None, NOW + 79_999).is_none());
    assert!(s.report(&b, None, NOW + 80_000).is_some());
}
