//! The client-only inputs to the daemon's phase machine (#732). Forwarders
//! to the daemon's dispatcher (#794); the logic is in `skein-daemon`'s
//! `dispatch/phase.rs`.

use skein_proto::Request;
use skein_proto::request::PhaseRequest;

use super::link::{Link, call_json};

/// One input only the webview can observe (keystrokes, the rendered Hermes
/// screen, a seam-submitted prompt). Fire-and-forget: a short mutex section.
///
/// `async` so it runs off the main thread (a sync command runs on it, once per
/// keystroke); Tauri requires a `Result` from an async command that borrows
/// its state. `input` is the daemon's `ClientPhaseInput`, decoded by the
/// dispatcher.
#[tauri::command]
pub(crate) async fn harness_phase_input(
    harness_id: String,
    input: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = PhaseRequest::Input { harness_id, input };
    call_json(&link, Request::Phase(request)).await
}

/// Every known harness's current phase state, each at the stream's current
/// seq. A client listens to `skein://harness-phase` first, then reads this,
/// and drops stream updates whose `seq` is not above the snapshot's.
#[tauri::command]
pub(crate) async fn harness_phase_snapshot(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, Request::Phase(PhaseRequest::Snapshot)).await
}
