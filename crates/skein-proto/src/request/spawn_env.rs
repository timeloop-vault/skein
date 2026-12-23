//! Spawn-environment requests: the twelve Settings "Shell & environment"
//! commands and the small platform lookups a harness spawn starts from.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::harness_kind::HarnessKind;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum SpawnEnvRequest {
    /// `spawn_settings_load`.
    SettingsLoad,
    /// `spawn_settings_save`; `settings` is the daemon's `SpawnSettings`.
    SettingsSave { settings: serde_json::Value },
    /// `default_agents_import`.
    DefaultAgentsImport {
        default_agents: BTreeMap<String, String>,
    },
    /// `default_agent_set`.
    DefaultAgentSet {
        kind: HarnessKind,
        agent: Option<String>,
    },
    /// `spawn_env_preview`.
    Preview,
    /// `list_harness_agents`.
    ListHarnessAgents {
        kind: HarnessKind,
        cwd: String,
        check: Option<String>,
    },
    /// `claude_cli_version`.
    ClaudeCliVersion,
    /// `opencode_cli_version`.
    OpencodeCliVersion,
    /// `harness_config_status`.
    HarnessConfigStatus,
    /// `spawn_env_reprobe`.
    Reprobe,
    /// `default_shell`.
    DefaultShell,
    /// `default_cwd`. The answer depends on where the connection comes from.
    /// Local socket: the home directory. Remote: the workspace root, the same
    /// string `workspaces.list` returns as `root`, or the refusal
    /// `no_workspace_root` when the daemon has none (#1022).
    DefaultCwd,
}

impl SpawnEnvRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::SettingsLoad => "settingsLoad",
            Self::SettingsSave { .. } => "settingsSave",
            Self::DefaultAgentsImport { .. } => "defaultAgentsImport",
            Self::DefaultAgentSet { .. } => "defaultAgentSet",
            Self::Preview => "preview",
            Self::ListHarnessAgents { .. } => "listHarnessAgents",
            Self::ClaudeCliVersion => "claudeCliVersion",
            Self::OpencodeCliVersion => "opencodeCliVersion",
            Self::HarnessConfigStatus => "harnessConfigStatus",
            Self::Reprobe => "reprobe",
            Self::DefaultShell => "defaultShell",
            Self::DefaultCwd => "defaultCwd",
        }
    }
}
