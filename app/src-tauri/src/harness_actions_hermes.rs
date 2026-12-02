//! The Tauri command forwarders over the Hermes `state.db` tail (#794). The
//! tail itself (and its tests) live in `skein_daemon::harness_actions_hermes`,
//! the commands' logic in `skein-daemon`'s `dispatch/hermes_actions.rs`.

use skein_proto::Request;
use skein_proto::request::HermesActionsRequest;

use crate::commands::link::{Link, call_json, now_json};

fn hermes(request: HermesActionsRequest) -> Request {
    Request::HermesActions(request)
}

/// Start (or replace) the state.db tail for a Hermes harness. The same
/// session again is a no-op; a different one replaces the tail.
/// `resumed`: the session already had spend, so per-turn cost starts from
/// its current totals instead of zero (unless a baseline was recorded).
#[tauri::command]
pub(crate) async fn hermes_actions_attach(
    harness_id: String,
    room_id: String,
    session_id: String,
    hermes_profile: Option<String>,
    resumed: Option<bool>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = HermesActionsRequest::Attach {
        harness_id,
        room_id,
        session_id,
        hermes_profile,
        resumed,
    };
    call_json(&link, hermes(request)).await
}

/// Stop the tail for `harness_id`. No-op if unknown, and while the runner
/// has the harness: the tail is then the daemon's own and outlives the
/// client's view (#731). Plain `fn`, so it never yields.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn hermes_actions_detach(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    now_json(
        &link,
        hermes(HermesActionsRequest::Detach { harness_id }),
        None,
    )
}

/// A real end of turn: record the turn's cost. `true` when a `turn_cost`
/// row was recorded; `false` for no tail, no session row or no growth.
#[tauri::command]
pub(crate) async fn hermes_actions_turn_end(
    harness_id: String,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, hermes(HermesActionsRequest::TurnEnd { harness_id })).await
}
