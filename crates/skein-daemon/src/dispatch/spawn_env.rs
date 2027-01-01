//! The spawn-environment group (#794): what the Settings "Shell &
//! environment" commands did. The six commands that are plain functions in
//! the app (load, preview, config status, reprobe, default shell and cwd) have
//! arms that never await, so they complete under `DaemonLink::request_now`.
//! `defaultCwd` is the one answer that depends on the request's origin (#1022).

use skein_proto::Response;
use skein_proto::request::SpawnEnvRequest;

use super::{ConnectionOrigin, Dispatcher, blocking, json, spawn_guarded};
use crate::event_sink;
use crate::review::{REVIEW_CHANGED_EVENT, ReviewChanged};
use crate::spawn_env::default_agents::{default_agent_set_impl, default_agents_import_impl};
use crate::spawn_env::lookups::{
    claude_cli_version_impl, default_cwd_impl, default_shell_impl, opencode_cli_version_impl,
    spawn_settings_save_impl,
};
use crate::spawn_env::state::spawn_settings_payload;
use crate::spawn_settings::{SentKeys, SpawnSettings, signoff_required};
use crate::workspaces::path_string;

pub(super) async fn dispatch(
    d: &Dispatcher,
    origin: &ConnectionOrigin,
    request: SpawnEnvRequest,
) -> Response {
    let spawn_env = std::sync::Arc::clone(&d.spawn_env);
    match request {
        SpawnEnvRequest::SettingsLoad => json(&spawn_settings_payload(&spawn_env)),
        SpawnEnvRequest::SettingsSave { settings } => {
            let sent = SentKeys::of(&settings);
            // The message a bad argument carried when Tauri decoded it.
            let settings: SpawnSettings = serde_json::from_value(settings).map_err(|e| {
                format!("invalid args `settings` for command `spawn_settings_save`: {e}")
            })?;
            let before = spawn_env.snapshot();
            let after = std::sync::Arc::clone(&spawn_env);
            let reply =
                blocking(move || spawn_settings_save_impl(&spawn_env, settings, sent)).await?;
            notify_signoff_changes(d, &before, &after.snapshot());
            json(&reply)
        }
        SpawnEnvRequest::DefaultAgentsImport { default_agents } => {
            json(&blocking(move || default_agents_import_impl(&spawn_env, default_agents)).await?)
        }
        SpawnEnvRequest::DefaultAgentSet { kind, agent } => json(
            &blocking(move || default_agent_set_impl(&spawn_env, kind, agent.as_deref())).await?,
        ),
        SpawnEnvRequest::Preview => json(&crate::pty::env_preview(&spawn_env.snapshot())),
        SpawnEnvRequest::ListHarnessAgents { kind, cwd, check } => {
            // On the blocking pool because it shells out to the harness CLI,
            // and boot fires several at once beside the agent API (#247).
            let settings = spawn_env.snapshot();
            let config = d.harness_config.clone();
            let reply = spawn_guarded(move || {
                let listing = crate::agents::list(kind, &cwd, &settings, Some(&config));
                crate::harness_argv::with_verdict(listing, check.as_deref())
            })?
            .await
            .map_err(|e| format!("agent discovery panicked: {e}"))?;
            json(&reply)
        }
        SpawnEnvRequest::ClaudeCliVersion => {
            let settings = spawn_env.snapshot();
            let version = spawn_guarded(move || claude_cli_version_impl(&settings))?
                .await
                .map_err(|e| format!("claude version probe panicked: {e}"))?;
            json(&version)
        }
        SpawnEnvRequest::OpencodeCliVersion => {
            let settings = spawn_env.snapshot();
            let version = spawn_guarded(move || opencode_cli_version_impl(&settings))?
                .await
                .map_err(|e| format!("opencode version probe panicked: {e}"))?;
            json(&version)
        }
        SpawnEnvRequest::HarnessConfigStatus => json(
            &d.harness_config
                .status(crate::hermes_profile::effective_root(&spawn_env.snapshot())),
        ),
        SpawnEnvRequest::Reprobe => {
            crate::pty::reprobe(spawn_env.data_dir.clone(), spawn_env.snapshot());
            json(&())
        }
        SpawnEnvRequest::DefaultShell => json(&default_shell_impl(&spawn_env)),
        SpawnEnvRequest::DefaultCwd => json(&default_cwd(d, origin)?),
    }
}

/// Refresh the review pane of every open room whose sign-off requirement the
/// save changed.
pub(super) fn notify_signoff_changes(
    d: &Dispatcher,
    before: &SpawnSettings,
    after: &SpawnSettings,
) {
    for room in d.rooms.rooms_if_loaded().unwrap_or_default() {
        if room.archived.is_none()
            && signoff_required(before, &room) != signoff_required(after, &room)
            && let Err(e) = event_sink::emit(
                d.events.as_ref(),
                REVIEW_CHANGED_EVENT,
                &ReviewChanged {
                    room_id: room.id.clone(),
                },
            )
        {
            tracing::warn!(room_id = room.id, error = %e, "spawn settings: review-changed emit failed");
        }
    }
}

/// The local socket gets the home directory. A remote connection gets the
/// workspace root: without one the home directory is outside its scope, so
/// the request is refused.
fn default_cwd(d: &Dispatcher, origin: &ConnectionOrigin) -> Result<String, String> {
    match origin {
        ConnectionOrigin::Local => Ok(default_cwd_impl()),
        ConnectionOrigin::Remote { .. } => d
            .workspaces
            .root()
            .map(|root| path_string(&root))
            .ok_or_else(|| "no_workspace_root".to_owned()),
        ConnectionOrigin::Peer { .. } => Err("peer_scope".to_owned()),
    }
}

/// Whether `request` can await anything that yields (#920). `true` is refused
/// by `DaemonLink::request_now` before it runs. No wildcard: a new command
/// has to decide.
pub(super) fn yields(request: &SpawnEnvRequest) -> bool {
    match request {
        SpawnEnvRequest::SettingsSave { .. }
        | SpawnEnvRequest::DefaultAgentsImport { .. }
        | SpawnEnvRequest::DefaultAgentSet { .. }
        | SpawnEnvRequest::ListHarnessAgents { .. }
        | SpawnEnvRequest::ClaudeCliVersion
        | SpawnEnvRequest::OpencodeCliVersion => true,
        SpawnEnvRequest::SettingsLoad
        | SpawnEnvRequest::Preview
        | SpawnEnvRequest::HarnessConfigStatus
        | SpawnEnvRequest::Reprobe
        | SpawnEnvRequest::DefaultShell
        | SpawnEnvRequest::DefaultCwd => false,
    }
}
