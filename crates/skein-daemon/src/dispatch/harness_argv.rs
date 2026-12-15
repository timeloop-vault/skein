//! The argv-construction group (#794): what the app's `harness_argv.rs`
//! commands did. `harness_fresh_cmd` took the `AppHandle` only to reach the
//! managed `SpawnEnvState`, which is the dispatcher's `spawn_env`.

use skein_proto::Response;
use skein_proto::request::HarnessArgvRequest;

use super::{Dispatcher, json, spawn_guarded};
use crate::harness_argv::{FreshCmdInput, ResumeRoomsInput, fresh_cmd, resume_rooms};

pub(super) async fn dispatch(d: &Dispatcher, request: HarnessArgvRequest) -> Response {
    match request {
        HarnessArgvRequest::FreshCmd { input } => {
            // The message a bad argument carried when Tauri decoded it.
            let input: FreshCmdInput = serde_json::from_value(input).map_err(|e| {
                format!("invalid args `input` for command `harness_fresh_cmd`: {e}")
            })?;
            let spawn_env = std::sync::Arc::clone(&d.spawn_env);
            // Probes the default shell, hence the blocking pool.
            let out = spawn_guarded(move || fresh_cmd(&spawn_env, &input))?
                .await
                .map_err(|e| e.to_string())?;
            json(&out)
        }
        HarnessArgvRequest::RoomsResumeCmds { input } => {
            let input: ResumeRoomsInput = serde_json::from_value(input).map_err(|e| {
                format!("invalid args `input` for command `rooms_resume_cmds`: {e}")
            })?;
            let out = spawn_guarded(move || resume_rooms(input))?
                .await
                .map_err(|e| e.to_string())?;
            json(&out)
        }
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &HarnessArgvRequest) -> bool {
    match request {
        HarnessArgvRequest::FreshCmd { .. } | HarnessArgvRequest::RoomsResumeCmds { .. } => true,
    }
}
