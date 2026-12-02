//! The argv-construction group (#794): what the app's `harness_argv.rs`
//! commands did. `harness_fresh_cmd` took the `AppHandle` only to reach the
//! managed `SpawnEnvState`, which is the dispatcher's `spawn_env`.

use skein_proto::Response;
use skein_proto::request::HarnessArgvRequest;

use super::{Dispatcher, json};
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
            let out = tokio::task::spawn_blocking(move || fresh_cmd(&spawn_env, &input))
                .await
                .map_err(|e| e.to_string())?;
            json(&out)
        }
        HarnessArgvRequest::RoomsResumeCmds { input } => {
            let input: ResumeRoomsInput = serde_json::from_value(input).map_err(|e| {
                format!("invalid args `input` for command `rooms_resume_cmds`: {e}")
            })?;
            let out = tokio::task::spawn_blocking(move || resume_rooms(input))
                .await
                .map_err(|e| e.to_string())?;
            json(&out)
        }
    }
}
