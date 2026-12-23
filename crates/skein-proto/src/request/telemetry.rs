//! Telemetry requests (#344): the roll-up of what was spent, in tokens and
//! USD.

use serde::{Deserialize, Serialize};

use crate::telemetry::{TelemetryGroupBy, TelemetryScope, TelemetryWindow};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TelemetryRequest {
    /// `telemetry_rollup`: the usage of a scope in a window, grouped one way;
    /// answers a `TelemetryRollup`.
    Rollup {
        scope: TelemetryScope,
        window: TelemetryWindow,
        group_by: TelemetryGroupBy,
    },
}

impl TelemetryRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Rollup { .. } => "rollup",
        }
    }
}
