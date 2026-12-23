//! The telemetry roll-up (#344, epic #257): what was spent, in tokens and
//! USD, for a scope, a window and a grouping. Pure data; the query lives in
//! `skein-daemon`'s `db/telemetry`.

use serde::{Deserialize, Serialize};

/// Whose usage to count.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TelemetryScope {
    Harness {
        harness_id: String,
    },
    Room {
        room_id: String,
    },
    /// Every room that is not archived.
    OpenRooms,
    /// Every room, archived ones included.
    AllRooms,
}

/// Which usage to count, by the time of its row. Days and months are
/// calendar ones in the daemon host's local time zone.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TelemetryWindow {
    Today,
    /// Today and the 6 days before it.
    Last7Days,
    /// Today and the 29 days before it.
    Last30Days,
    /// One calendar month, `YYYY-MM`.
    Month {
        month: String,
    },
    /// Everything, undated usage included.
    All,
    /// `from_ms <= t < to_ms`, epoch ms.
    Range {
        from_ms: i64,
        to_ms: i64,
    },
}

/// What one bucket stands for.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TelemetryGroupBy {
    Model,
    Day,
    Room,
    Harness,
    Agent,
}

/// The value a bucket's rows share.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TelemetryKey {
    /// `None`: the rows name no model.
    Model {
        model: Option<String>,
    },
    /// A local `YYYY-MM-DD`. `None`: the rows carry no date.
    Day {
        day: Option<String>,
    },
    Room {
        room_id: String,
    },
    Harness {
        harness_id: String,
        room_id: String,
    },
    /// A subagent type, or with `subagent` false the harness's own session
    /// (`agent` is then `None`). A subagent of unknown type is `None` with
    /// `subagent` true.
    Agent {
        agent: Option<String>,
        subagent: bool,
    },
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryTokens {
    /// Uncached input.
    pub input: u64,
    /// For Claude, thinking included.
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    /// Reasoning tokens a tool counts apart from `output` (opencode,
    /// Hermes). Always 0 for Claude.
    pub reasoning: u64,
}

/// One model seen in a set of rows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryModel {
    pub model: String,
    /// The display name (`opus 4.7`), or `model` itself.
    pub short: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryTotals {
    pub tokens: TelemetryTokens,
    /// Claude: list prices. Any other tool: the cost it reported itself.
    pub cost_usd: f64,
    /// API responses. A Hermes row covers one whole turn and counts as 1.
    pub calls: u64,
    pub turns: u64,
    /// Calls that used tokens but have no known cost. Their tokens are
    /// counted and their cost is 0, so above 0 `cost_usd` is too low.
    pub unpriced_calls: u64,
    /// Sorted by id.
    pub models: Vec<TelemetryModel>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryBucket {
    pub key: TelemetryKey,
    #[serde(flatten)]
    pub totals: TelemetryTotals,
}

/// Claude Code's own cost figure for a harness beside Skein's, so a drift in
/// the price table shows. Independent of the window: upstream's figure is
/// cumulative over a session and cannot be cut.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryUpstreamCheck {
    pub harness_id: String,
    /// The newest `cost_state` total: one session, subagents included.
    pub upstream_usd: f64,
    /// When upstream reported it, epoch ms.
    pub as_of_ms: i64,
    /// Skein's figure for all the harness's Claude calls up to `as_of_ms`.
    /// It covers every session the harness had, so it may be the larger.
    pub priced_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TelemetryRollup {
    /// The window as resolved: `since_ms <= t < until_ms`; both absent for
    /// `all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since_ms: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until_ms: Option<i64>,
    pub total: TelemetryTotals,
    /// Days ascending with the undated bucket last; any other grouping by
    /// cost, highest first.
    pub buckets: Vec<TelemetryBucket>,
    /// The scope's usage that carries no date. The `all` window counts it in
    /// `total`; every other window leaves it out of `total` and `buckets`.
    pub undated: TelemetryTotals,
    /// How many harnesses in the scope have known gaps in their Claude
    /// history (#343). Absent until the rebuild has checked them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub incomplete_harnesses: Option<u32>,
    /// One entry per harness in the scope that has a `cost_state` row and
    /// recorded Claude calls before it.
    pub upstream: Vec<TelemetryUpstreamCheck>,
}

#[cfg(test)]
mod tests;
