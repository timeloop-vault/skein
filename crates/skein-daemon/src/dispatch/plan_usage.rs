//! The plan-usage group (#900): the read of the plan's rate-limit windows
//! the status line hook reported.

use skein_proto::Response;
use skein_proto::request::PlanUsageRequest;

use super::{Dispatcher, json};

pub(super) fn dispatch(d: &Dispatcher, request: &PlanUsageRequest) -> Response {
    match request {
        // The PlanUsage, or JSON null when nothing was ever reported.
        PlanUsageRequest::Snapshot => {
            let now_ms = u64::try_from(crate::review::now_ms()).unwrap_or(0);
            json(&d.plan_usage.snapshot(now_ms))
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &PlanUsageRequest) -> bool {
    match request {
        PlanUsageRequest::Snapshot => false,
    }
}
