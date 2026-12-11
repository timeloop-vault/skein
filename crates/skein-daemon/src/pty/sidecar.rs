//! The environment of the opencode `serve` sidecar (#676): exactly what a
//! PTY spawn of the same harness would get, as owned pairs.

use std::ffi::OsString;
use std::path::PathBuf;

use portable_pty::CommandBuilder;

use super::env::{apply_env, env_pairs};
use super::probe::probe_result;
use crate::agent_endpoint::HarnessIdentity;
use crate::harness_config::HarnessConfig;
use crate::harness_kind::HarnessKind;
use crate::spawn_settings::SpawnSettings;

/// Variables the sidecar manager (server) and the TUI binding (client) set
/// themselves; an inherited value must never survive into either.
const PASSWORD_VARS: [&str; 2] = ["OPENCODE_PASSWORD", "OPENCODE_SERVER_PASSWORD"];

fn is_password_var(key: &std::ffi::OsStr) -> bool {
    let key = key.to_string_lossy();
    PASSWORD_VARS.iter().any(|v| key.eq_ignore_ascii_case(v))
}

/// Drop every inherited opencode password variable from a builder (any
/// case). A bound TUI spawn runs this before its own secret is applied, so
/// an inherited `OPENCODE_SERVER_PASSWORD` never reaches the TUI either.
pub(super) fn strip_password_vars(builder: &mut CommandBuilder) {
    let keys: Vec<OsString> = env_pairs(builder)
        .into_iter()
        .map(|(k, _)| k)
        .filter(|k| is_password_var(k))
        .collect();
    for key in keys {
        builder.env_remove(key);
    }
}

/// Build the sidecar's environment: the PTY policy (`apply_env` with the
/// login-shell probe, the room's agent identity, #215 injection for
/// opencode so `OPENCODE_CONFIG` is set, and the env profile), minus any
/// inherited opencode password. Blocks on the probe like `spawn` does.
pub fn sidecar_env(
    exe: &str,
    settings: &SpawnSettings,
    agent: Option<&HarnessIdentity>,
    harness_config: Option<&HarnessConfig>,
    env_profile: Option<&str>,
) -> Vec<(OsString, OsString)> {
    let program = HarnessKind::Opencode
        .program()
        .expect("opencode has a program");
    let injection = crate::harness_config::injection_for(
        HarnessKind::Opencode,
        program,
        harness_config,
        settings,
        agent,
        crate::harness_config::OpencodeConfigShape::V2,
    );
    let mut builder = CommandBuilder::new(exe);
    apply_env(
        &mut builder,
        settings,
        probe_result(),
        agent,
        &injection,
        env_profile,
    );
    env_pairs(&builder)
        .into_iter()
        .filter(|(k, _)| !is_password_var(k))
        .collect()
}

/// Variables a terminal harness gets that mean nothing to a piped child.
const TERMINAL_ONLY_VARS: [&str; 2] = ["TERM", "COLORTERM"];

/// Claude Code marks a child it starts itself with this; a Claude that
/// inherits it runs with transcript saving off. The PTY policy strips it
/// with the other host-terminal variables, but only while "strip host
/// environment" is on, so the structured child drops it always.
const CHILD_SESSION_VAR: &str = "CLAUDE_CODE_CHILD_SESSION";

/// The environment of a structured Claude harness (#937) and where its
/// plugin lives.
#[derive(Debug, Clone)]
pub struct StructuredEnv {
    pub env: Vec<(OsString, OsString)>,
    /// `Some` exactly when the #215 Claude plugin injection applies to this
    /// spawn (setting on, bundle found, an agent identity exists).
    pub plugin_dir: Option<PathBuf>,
}

/// Build the environment of a structured Claude harness: what a PTY claude
/// harness gets (`apply_env`: login-shell probe, PATH merge, host-terminal
/// stripping, the user's extra env and profile, the room's agent identity
/// as `SKEIN_REVIEW_URL`/`_TOKEN`/`SKEIN_ROOM_ID`/`SKEIN_HARNESS_ID`), minus
/// `TERM`/`COLORTERM` and the inherited `CLAUDE_CODE_CHILD_SESSION`, plus the
/// plugin dir the PTY would pass as `--plugin-dir`. Blocks on the probe like
/// `spawn` does. `agent` comes from `command::harness_identity`.
pub fn structured_claude_env(
    exe: &str,
    settings: &SpawnSettings,
    agent: Option<&HarnessIdentity>,
    harness_config: Option<&HarnessConfig>,
    env_profile: Option<&str>,
) -> StructuredEnv {
    let program = HarnessKind::Claude.program().expect("claude has a program");
    let injection = crate::harness_config::injection_for(
        HarnessKind::Claude,
        program,
        harness_config,
        settings,
        agent,
        crate::harness_config::OpencodeConfigShape::V1,
    );
    let plugin_dir = injection
        .args
        .iter()
        .position(|a| a == "--plugin-dir")
        .and_then(|i| injection.args.get(i + 1))
        .map(PathBuf::from);
    let mut builder = CommandBuilder::new(exe);
    apply_env(
        &mut builder,
        settings,
        probe_result(),
        agent,
        &injection,
        env_profile,
    );
    // No status line wrapper here; drop an inherited user command too.
    super::env::apply_statusline_env(&mut builder, None);
    let env = env_pairs(&builder)
        .into_iter()
        .filter(|(k, _)| {
            let key = k.to_string_lossy();
            !TERMINAL_ONLY_VARS
                .iter()
                .chain(&[CHILD_SESSION_VAR])
                .any(|v| key.eq_ignore_ascii_case(v))
        })
        .collect();
    StructuredEnv { env, plugin_dir }
}

#[cfg(test)]
mod tests {
    use super::{is_password_var, strip_password_vars};
    use portable_pty::CommandBuilder;
    use std::ffi::OsStr;

    #[test]
    fn strip_removes_password_vars_only() {
        let mut b = CommandBuilder::new("x");
        b.env("OPENCODE_SERVER_PASSWORD", "a");
        b.env("opencode_password", "b");
        b.env("SKEIN_KEEP", "c");
        strip_password_vars(&mut b);
        let keys: Vec<String> = super::env_pairs(&b)
            .into_iter()
            .map(|(k, _)| k.to_string_lossy().to_ascii_uppercase())
            .collect();
        assert!(keys.contains(&"SKEIN_KEEP".to_owned()));
        assert!(!keys.iter().any(|k| k.contains("OPENCODE_")));
    }

    #[test]
    fn password_vars_match_case_insensitively() {
        assert!(is_password_var(OsStr::new("OPENCODE_PASSWORD")));
        assert!(is_password_var(OsStr::new("opencode_server_password")));
        assert!(!is_password_var(OsStr::new("OPENCODE_CONFIG")));
    }
}
