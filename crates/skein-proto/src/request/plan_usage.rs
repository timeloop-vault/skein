//! Plan-usage requests (#900): the read of the Claude plan's rate-limit
//! windows the daemon learned from the status line.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum PlanUsageRequest {
    /// `plan_usage_snapshot`: the current `PlanUsage`, or JSON null when
    /// nothing is known.
    Snapshot,
}

impl PlanUsageRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
        }
    }
}
