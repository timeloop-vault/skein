//! Argv construction commands (#730): the daemon builds the argv, so the
//! webview no longer does. It picks no opencode port: the spawn does (#754).
//! Forwarders to the daemon's dispatcher (#794); the logic is in
//! `skein-daemon`'s `dispatch/harness_argv.rs`. `input` is the daemon's
//! `FreshCmdInput` / `ResumeRoomsInput`, decoded by the dispatcher.

use skein_proto::Request;
use skein_proto::request::HarnessArgvRequest;

use super::link::{Link, call_json};

fn argv(request: HarnessArgvRequest) -> Request {
    Request::HarnessArgv(request)
}

/// Argv for a brand-new harness; probes the
/// default shell, hence the blocking pool in the daemon.
#[tauri::command]
pub(crate) async fn harness_fresh_cmd(
    input: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, argv(HarnessArgvRequest::FreshCmd { input })).await
}

/// Rooms rebuilt into resume form (boot, or unarchive).
#[tauri::command]
pub(crate) async fn rooms_resume_cmds(
    input: serde_json::Value,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, argv(HarnessArgvRequest::RoomsResumeCmds { input })).await
}
