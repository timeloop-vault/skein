//! The phase group (#794): the webview's client-only inputs to the phase
//! machine and the snapshot it reads before applying the stream.

use skein_proto::Response;
use skein_proto::request::PhaseRequest;

use super::{Dispatcher, arg, json};
use crate::harness_phase::ClientPhaseInput;

// Async only to match the other groups' arms; nothing here yields.
#[allow(clippy::unused_async)]
pub(super) async fn dispatch(
    d: &Dispatcher,
    client: Option<u64>,
    request: PhaseRequest,
) -> Response {
    match request {
        // Fire-and-forget: a short mutex section, so no blocking pool.
        PhaseRequest::Input { harness_id, input } => {
            let input: ClientPhaseInput = arg("harness_phase_input", "input", input)?;
            d.harness_runner
                .client_phase_input(&harness_id, client, input);
            json(&())
        }
        // Every known harness's phase state, each at the stream's current
        // seq: a client listens first, reads this, and drops stream updates
        // whose `seq` is not above the snapshot's.
        PhaseRequest::Snapshot => json(&d.phase.stream_snapshot()),
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &PhaseRequest) -> bool {
    match request {
        PhaseRequest::Input { .. } | PhaseRequest::Snapshot => false,
    }
}
