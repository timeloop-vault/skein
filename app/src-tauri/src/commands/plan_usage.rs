//! The plan-usage read (#900). A forwarder to the daemon's dispatcher; the
//! logic is in `skein-daemon`'s `dispatch/plan_usage.rs`.

use skein_proto::Request;
use skein_proto::request::PlanUsageRequest;

use super::link::{Link, call_json};

/// The latest Claude plan usage the status line reported (a `PlanUsage`), or
/// null when nothing is known. Live changes arrive on `skein://plan-usage`.
#[tauri::command]
pub(crate) async fn plan_usage_snapshot(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::PlanUsage(PlanUsageRequest::Snapshot)).await
}
