//! Plan usage as Claude Code's status line reports it (#900). Pure data; the
//! parsing and the latest-report state live in `skein-daemon`'s
//! `plan_usage.rs`.

use serde::{Deserialize, Serialize};

/// One limit window. `key` is whatever Claude Code named it (`five_hour`,
/// `seven_day`, `spend_limit`, or a key not known yet).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanUsageWindow {
    pub key: String,
    /// 0-100 for the time windows; a spend limit may exceed 100.
    pub used_percentage: f64,
    /// Unix epoch seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
}

/// The latest plan-usage report: its windows, when the daemon heard it
/// (epoch ms) and which harness sent it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlanUsage {
    pub windows: Vec<PlanUsageWindow>,
    pub reported_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub harness_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_camel_case_json() {
        let usage = PlanUsage {
            windows: vec![PlanUsageWindow {
                key: "seven_day".into(),
                used_percentage: 23.0,
                resets_at: Some(1_797_235_200),
                used_usd: None,
                limit_usd: None,
                period: None,
            }],
            reported_at_ms: 5,
            harness_id: Some("h1".into()),
        };
        let json = serde_json::to_string(&usage).unwrap();
        assert_eq!(
            json,
            r#"{"windows":[{"key":"seven_day","usedPercentage":23.0,"resetsAt":1797235200}],"reportedAtMs":5,"harnessId":"h1"}"#
        );
        assert_eq!(serde_json::from_str::<PlanUsage>(&json).unwrap(), usage);
    }
}
