//! The plan-usage read (#900). A forwarder to the daemon's dispatcher; the
//! logic is in `skein-daemon`'s `dispatch/plan_usage.rs`.

use skein_proto::Request;
use skein_proto::request::PlanUsageRequest;

use super::link::{DaemonArg, call_json};

/// The latest Claude plan usage the status line reported (a `PlanUsage`), or
/// null when nothing is known. Live changes arrive on `skein://plan-usage`.
#[tauri::command]
pub(crate) async fn plan_usage_snapshot(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, Request::PlanUsage(PlanUsageRequest::Snapshot)).await
}
