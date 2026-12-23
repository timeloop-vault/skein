//! The telemetry group (#344): the usage roll-up, read on the blocking pool
//! over a read-only connection of its own.

use skein_proto::Response;
use skein_proto::request::TelemetryRequest;
use skein_proto::telemetry::TelemetryScope;

use super::{Dispatcher, blocking, json};
use crate::db::{RollupQuery, Zone};

pub(super) async fn dispatch(d: &Dispatcher, request: TelemetryRequest) -> Response {
    match request {
        TelemetryRequest::Rollup {
            scope,
            window,
            group_by,
        } => {
            let (rooms, harness) = resolve(d, scope)?;
            let db = d.db.clone();
            json(
                &blocking(move || {
                    db.usage_reader()?.telemetry_rollup(&RollupQuery {
                        rooms: rooms.as_deref(),
                        harness: harness.as_deref(),
                        window: &window,
                        group_by,
                        now_ms: crate::review::now_ms(),
                        zone: Zone::Local,
                    })
                })
                .await?,
            )
        }
    }
}

/// The scope as the query takes it: room ids (`None` = all rooms) and a
/// harness id. The room store is the authority on which rooms are open.
fn resolve(
    d: &Dispatcher,
    scope: TelemetryScope,
) -> Result<(Option<Vec<String>>, Option<String>), String> {
    Ok(match scope {
        TelemetryScope::Harness { harness_id } => (None, Some(harness_id)),
        TelemetryScope::Room { room_id } => (Some(vec![room_id]), None),
        TelemetryScope::OpenRooms => {
            let rooms = d
                .rooms
                .rooms_if_loaded()
                .ok_or("the rooms are not loaded")?;
            let open = rooms
                .into_iter()
                .filter(|r| r.archived.is_none())
                .map(|r| r.id)
                .collect();
            (Some(open), None)
        }
        TelemetryScope::AllRooms => (None, None),
    })
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &TelemetryRequest) -> bool {
    match request {
        TelemetryRequest::Rollup { .. } => true,
    }
}
