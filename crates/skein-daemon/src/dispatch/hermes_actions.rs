//! The Hermes tail group (#794): what the `hermes_actions_*` commands did.
//! `Detach` is a plain function in the app, so its arm never awaits and it
//! completes under `DaemonLink::request_now`.

use skein_proto::Response;
use skein_proto::request::HermesActionsRequest;

use super::{Dispatcher, blocking, json};

pub(super) async fn dispatch(d: &Dispatcher, request: HermesActionsRequest) -> Response {
    match request {
        // Start (or replace) the state.db tail for a Hermes harness. The same
        // session again is a no-op; a different one replaces the tail.
        // `resumed`: the session already had spend, so per-turn cost starts
        // from its current totals instead of zero (unless a baseline was
        // recorded).
        HermesActionsRequest::Attach {
            harness_id,
            room_id,
            session_id,
            hermes_profile,
            resumed,
        } => {
            let settings = d.spawn_env.snapshot();
            let state_db = crate::resume::profile_db(&settings, hermes_profile.as_deref())
                .ok_or_else(|| "no Hermes home or invalid profile".to_string())?;
            json(
                &d.hermes_actions
                    .attach(
                        harness_id,
                        room_id,
                        session_id,
                        state_db,
                        resumed.unwrap_or(false),
                    )
                    .await?,
            )
        }
        // No-op if unknown, and while the runner has the harness: the tail is
        // then the daemon's own and outlives the client's view (#731).
        HermesActionsRequest::Detach { harness_id } => {
            if d.harness_runner.pty_id(&harness_id).is_none() {
                d.hermes_actions.detach(&harness_id);
            }
            json(&())
        }
        // A real end of turn: record the turn's cost. `true` when a
        // `turn_cost` row was recorded; `false` for no tail, no session row or
        // no growth.
        HermesActionsRequest::TurnEnd { harness_id } => {
            let Some(tail) = d.hermes_actions.tail(&harness_id) else {
                return json(&false);
            };
            json(&blocking(move || tail.turn_end()).await?)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &HermesActionsRequest) -> bool {
    match request {
        HermesActionsRequest::Attach { .. } | HermesActionsRequest::TurnEnd { .. } => true,
        HermesActionsRequest::Detach { .. } => false,
    }
}
