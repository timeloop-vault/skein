//! Plan usage from Claude Code's status line (#900): parse the `rate_limits`
//! object and keep the latest report. Pure; every function takes `now_ms`.

use std::sync::Mutex;

use serde_json::Value;
use skein_proto::{PlanUsage, PlanUsageWindow};

/// The event a changed report is broadcast on.
pub const PLAN_USAGE_EVENT: &str = "skein://plan-usage";

/// An unchanged report is still broadcast this often, in ms.
const REBROADCAST_MS: u64 = 60_000;

fn rank(key: &str) -> u8 {
    match key {
        "five_hour" => 0,
        "seven_day" => 1,
        "spend_limit" => 3,
        _ => 2,
    }
}

fn epoch_seconds(v: &Value) -> Option<i64> {
    if let Some(i) = v.as_i64() {
        return Some(i);
    }
    #[allow(clippy::cast_possible_truncation)]
    v.as_f64().filter(|f| f.is_finite()).map(|f| f as i64)
}

/// Above this an epoch value is milliseconds (1e11 s is year 5138).
const MS_THRESHOLD: i64 = 100_000_000_000;

/// `resets_at` in epoch seconds; milliseconds are divided down, zero or
/// negative is unknown.
fn resets_at_seconds(v: &Value) -> Option<i64> {
    let n = epoch_seconds(v)?;
    let n = if n > MS_THRESHOLD { n / 1000 } else { n };
    (n > 0).then_some(n)
}

/// Every window in `status_line.rate_limits`, in a stable order. `None` when
/// there is no `rate_limits` object, so the caller keeps its previous report.
#[must_use]
pub fn parse_windows(status_line: &Value) -> Option<Vec<PlanUsageWindow>> {
    let limits = status_line.get("rate_limits")?.as_object()?;
    let mut windows: Vec<PlanUsageWindow> = limits
        .iter()
        .filter_map(|(key, v)| {
            let obj = v.as_object()?;
            let used_percentage = obj.get("used_percentage")?.as_f64()?;
            if !used_percentage.is_finite() || used_percentage < 0.0 {
                return None;
            }
            Some(PlanUsageWindow {
                key: key.clone(),
                used_percentage,
                resets_at: obj.get("resets_at").and_then(resets_at_seconds),
                used_usd: obj.get("used_usd").and_then(Value::as_f64),
                limit_usd: obj.get("limit_usd").and_then(Value::as_f64),
                period: obj.get("period").and_then(Value::as_str).map(str::to_owned),
            })
        })
        .collect();
    windows.sort_by(|a, b| {
        rank(&a.key)
            .cmp(&rank(&b.key))
            .then_with(|| a.key.cmp(&b.key))
    });
    Some(windows)
}

/// Removes windows whose `resets_at` is at or before `now_ms`. A window
/// without `resets_at` stays.
#[must_use]
pub fn drop_expired(windows: Vec<PlanUsageWindow>, now_ms: u64) -> Vec<PlanUsageWindow> {
    let secs = i64::try_from(now_ms / 1000).unwrap_or(i64::MAX);
    windows
        .into_iter()
        .filter(|w| w.resets_at.is_none_or(|r| r > secs))
        .collect()
}

#[derive(Default)]
struct Inner {
    latest: Option<PlanUsage>,
    last_broadcast_ms: Option<u64>,
}

/// The latest report, shared behind an `Arc`.
#[derive(Default)]
pub struct PlanUsageState {
    inner: Mutex<Inner>,
}

impl PlanUsageState {
    /// Stores a status-line report. Returns it only when it should be
    /// broadcast: the windows changed, or the last broadcast is 60 s old.
    /// `None` without `rate_limits`, leaving the state untouched.
    pub fn report(
        &self,
        status_line: &Value,
        harness_id: Option<&str>,
        now_ms: u64,
    ) -> Option<PlanUsage> {
        let windows = drop_expired(parse_windows(status_line)?, now_ms);
        let report = PlanUsage {
            windows,
            reported_at_ms: now_ms,
            harness_id: harness_id.map(str::to_owned),
        };
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let changed = inner
            .latest
            .as_ref()
            .is_none_or(|prev| prev.windows != report.windows);
        let stale = inner
            .last_broadcast_ms
            .is_none_or(|t| now_ms.saturating_sub(t) >= REBROADCAST_MS);
        inner.latest = Some(report.clone());
        if changed || stale {
            inner.last_broadcast_ms = Some(now_ms);
            Some(report)
        } else {
            None
        }
    }

    /// The latest report with expired windows dropped; `None` when nothing
    /// was ever reported.
    #[must_use]
    pub fn snapshot(&self, now_ms: u64) -> Option<PlanUsage> {
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut usage = inner.latest.clone()?;
        usage.windows = drop_expired(usage.windows, now_ms);
        Some(usage)
    }
}

#[cfg(test)]
mod tests;
