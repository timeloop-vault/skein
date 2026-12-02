//! The spawn environment: the Settings "Shell & environment" commands and
//! the small platform lookups (default shell, home, cwd) a harness spawn
//! starts from. Forwarders to the daemon's dispatcher (#794); the logic is
//! in `skein-daemon`'s `dispatch/spawn_env.rs`. A command keeps its kind:
//! the plain `fn`s forward with `now_json`, the async ones with `call_json`.

use std::collections::BTreeMap;

use skein_proto::Request;
use skein_proto::request::SpawnEnvRequest;

use super::link::{Link, call_json, now_json};

pub(crate) use skein_daemon::spawn_env::state::{SpawnEnvState, home_dir};

fn env(request: SpawnEnvRequest) -> Request {
    Request::SpawnEnv(request)
}

#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn spawn_settings_load(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    now_json(&link, env(SpawnEnvRequest::SettingsLoad), None)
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
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, env(SpawnEnvRequest::SettingsSave { settings })).await
}

/// One-time, non-overwriting import of the old frontend `defaultAgents`
/// pref into settings.json (#730). Returns `{imported, defaultAgents}`.
#[tauri::command]
pub(crate) async fn default_agents_import(
    default_agents: BTreeMap<String, String>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = SpawnEnvRequest::DefaultAgentsImport { default_agents };
    call_json(&link, env(request)).await
}

/// Set (or, with a null / blank `agent`, clear) one kind's default agent;
/// returns the whole new `{kind: agent}` map (#730).
#[tauri::command]
pub(crate) async fn default_agent_set(
    kind: crate::harness_kind::HarnessKind,
    agent: Option<String>,
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, env(SpawnEnvRequest::DefaultAgentSet { kind, agent })).await
}

/// The environment a harness would get if it spawned right now. Built by
/// the *same* code the spawn path runs, so the panel can't drift from reality.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn spawn_env_preview(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    now_json(&link, env(SpawnEnvRequest::Preview), None)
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
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    let request = SpawnEnvRequest::ListHarnessAgents { kind, cwd, check };
    call_json(&link, env(request)).await
}

/// The installed Claude Code version, from `claude --version` (#491).
/// Anything that stops an answer is `Ok(None)`.
#[tauri::command]
pub(crate) async fn claude_cli_version(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, env(SpawnEnvRequest::ClaudeCliVersion)).await
}

/// The major opencode version a spawn would run (#675), from
/// `opencode --version`. `Ok(None)` = unknown; the caller treats it as v1.
#[tauri::command]
pub(crate) async fn opencode_cli_version(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    call_json(&link, env(SpawnEnvRequest::OpencodeCliVersion)).await
}

/// What Skein injects into each agent CLI so it can reach the review
/// API, and where the shipped bundle resolved to (#215 E3).
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn harness_config_status(
    link: tauri::State<'_, Link>,
) -> Result<serde_json::Value, String> {
    now_json(&link, env(SpawnEnvRequest::HarnessConfigStatus), None)
}

#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn spawn_env_reprobe(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    now_json(&link, env(SpawnEnvRequest::Reprobe), None)
}

/// argv for the user's default interactive shell on this platform. Used
/// as the fallback when the new-harness picker doesn't have a more
/// specific binary in mind.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn default_shell(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    now_json(&link, env(SpawnEnvRequest::DefaultShell), None)
}

/// User's home directory as a path string. Used as the default cwd
/// for newly-spawned harnesses until Phase 4 wires real worktrees.
#[allow(clippy::needless_pass_by_value)]
#[tauri::command]
pub(crate) fn default_cwd(link: tauri::State<'_, Link>) -> Result<serde_json::Value, String> {
    now_json(&link, env(SpawnEnvRequest::DefaultCwd), None)
}
