//! The telemetry roll-up (#344). A forwarder to the daemon's dispatcher; the
//! logic is in `skein-daemon`'s `dispatch/telemetry.rs`.

use skein_proto::Request;
use skein_proto::request::TelemetryRequest;
use skein_proto::telemetry::{TelemetryGroupBy, TelemetryScope, TelemetryWindow};

use super::link::{DaemonArg, call_json};

/// What was spent in a scope and a window, grouped one way (a
/// `TelemetryRollup`).
#[tauri::command]
pub(crate) async fn telemetry_rollup(
    scope: TelemetryScope,
    window: TelemetryWindow,
    group_by: TelemetryGroupBy,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let request = TelemetryRequest::Rollup {
        scope,
        window,
        group_by,
    };
    call_json(&daemon, Request::Telemetry(request)).await
}
