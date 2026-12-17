//! The spawn environment: the Settings "Shell & environment" commands and
//! the small platform lookups (default shell, home, cwd) a harness spawn
//! starts from. Forwarders to the daemon's dispatcher (#794); the logic is
//! in `skein-daemon`'s `dispatch/spawn_env.rs`. All forward with `call_json`.

use std::collections::BTreeMap;

use skein_proto::Request;
use skein_proto::request::SpawnEnvRequest;

use super::link::{DaemonArg, call_json};

pub(crate) use skein_daemon::spawn_env::state::home_dir;

fn env(request: SpawnEnvRequest) -> Request {
    Request::SpawnEnv(request)
}

#[tauri::command]
pub(crate) async fn spawn_settings_load(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::SettingsLoad)).await
}

/// Persist the environment settings and immediately re-probe.
///
/// Re-probing here rather than lazily matters: the shell the user just
/// picked is the shell whose `PATH` the next harness should get, and a
/// spawn racing the save would otherwise keep the old shell's answer for
/// the rest of the process's life.
///
/// Note the two different lifetimes, which the UI states explicitly:
/// `PATH` additions and the captured environment apply to the *next
/// spawn of any harness*, whereas the shell is baked into `Harness.cmd`
/// when a shell harness is created and persisted from there — so
/// existing harnesses are never rewritten behind the user's back.
///
/// Async: writes the settings file to disk (#171). `settings` is the
/// daemon's `SpawnSettings`, decoded by the dispatcher.
#[tauri::command]
pub(crate) async fn spawn_settings_save(
    settings: serde_json::Value,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::SettingsSave { settings })).await
}

/// One-time, non-overwriting import of the old frontend `defaultAgents`
/// pref into settings.json (#730). Returns `{imported, defaultAgents}`.
#[tauri::command]
pub(crate) async fn default_agents_import(
    default_agents: BTreeMap<String, String>,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let request = SpawnEnvRequest::DefaultAgentsImport { default_agents };
    call_json(&daemon, env(request)).await
}

/// Set (or, with a null / blank `agent`, clear) one kind's default agent;
/// returns the whole new `{kind: agent}` map (#730).
#[tauri::command]
pub(crate) async fn default_agent_set(
    kind: crate::harness_kind::HarnessKind,
    agent: Option<String>,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    call_json(
        &daemon,
        env(SpawnEnvRequest::DefaultAgentSet { kind, agent }),
    )
    .await
}

/// The environment a harness would get if it spawned right now. Built by
/// the *same* code the spawn path runs, so the panel can't drift from reality.
#[tauri::command]
pub(crate) async fn spawn_env_preview(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::Preview)).await
}

/// Which agents `kind` will accept at `--agent` for a harness spawned
/// in `cwd` (#246). Answers the picker in #247.
///
/// `async` deliberately: this shells out to the harness CLI, which the
/// daemon runs on the blocking pool (#171). Never `Err` for "found
/// nothing" — the DTO carries `degraded` and `unsupported` instead.
///
/// `kind` deserializes as `HarnessKind` (#116): an unknown kind string
/// fails the invoke instead of falling through to `unsupported`.
#[tauri::command]
pub(crate) async fn list_harness_agents(
    kind: crate::harness_kind::HarnessKind,
    cwd: String,
    check: Option<String>,
    daemon: DaemonArg,
) -> Result<serde_json::Value, String> {
    let request = SpawnEnvRequest::ListHarnessAgents { kind, cwd, check };
    call_json(&daemon, env(request)).await
}

/// The installed Claude Code version, from `claude --version` (#491).
/// Anything that stops an answer is `Ok(None)`.
#[tauri::command]
pub(crate) async fn claude_cli_version(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::ClaudeCliVersion)).await
}

/// The major opencode version a spawn would run (#675), from
/// `opencode --version`. `Ok(None)` = unknown; the caller treats it as v1.
#[tauri::command]
pub(crate) async fn opencode_cli_version(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::OpencodeCliVersion)).await
}

/// What Skein injects into each agent CLI so it can reach the review
/// API, and where the shipped bundle resolved to (#215 E3).
#[tauri::command]
pub(crate) async fn harness_config_status(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::HarnessConfigStatus)).await
}

#[tauri::command]
pub(crate) async fn spawn_env_reprobe(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::Reprobe)).await
}

/// argv for the user's default interactive shell on this platform. Used
/// as the fallback when the new-harness picker doesn't have a more
/// specific binary in mind.
#[tauri::command]
pub(crate) async fn default_shell(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::DefaultShell)).await
}

/// User's home directory as a path string. Used as the default cwd
/// for newly-spawned harnesses until Phase 4 wires real worktrees.
#[tauri::command]
pub(crate) async fn default_cwd(daemon: DaemonArg) -> Result<serde_json::Value, String> {
    call_json(&daemon, env(SpawnEnvRequest::DefaultCwd)).await
}
