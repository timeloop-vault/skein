//! The daemon's own lifecycle (#798): status and stop.

use skein_proto::Response;
use skein_proto::lifecycle::DaemonStatus;
use skein_proto::request::DaemonRequest;

use super::{Dispatcher, json};
use crate::lifecycle::running_harnesses;

fn snapshot(d: &Dispatcher) -> DaemonStatus {
    DaemonStatus {
        pid: std::process::id(),
        daemon_id: d.identity.daemon_id.clone(),
        host_name: d.identity.host_name.clone(),
        running: running_harnesses(&d.rooms, &d.harness_runner),
    }
}

pub(super) fn dispatch(d: &Dispatcher, request: &DaemonRequest) -> Response {
    match request {
        DaemonRequest::Status => json(&snapshot(d)),
        DaemonRequest::PerfSpans => json(&crate::perf_spans::drain_named()),
        DaemonRequest::Stop => {
            // The snapshot comes first: it names what the stop is about to
            // end. The process's own shutdown path does the stopping.
            let status = snapshot(d);
            d.lifecycle.request_stop("stop request")?;
            json(&status)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &DaemonRequest) -> bool {
    match request {
        DaemonRequest::Status | DaemonRequest::PerfSpans | DaemonRequest::Stop => false,
    }
}
