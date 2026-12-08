//! How a harness comes up already knowing how to reach Skein's review
//! API (#215, epic #52 E).
//!
//! #213 put `SKEIN_REVIEW_URL` and the room's bearer token into every
//! harness's environment, but a variable nobody reads changes nothing:
//! each agent CLI still had to be told, by hand, that there is an MCP
//! server at that address. This module is the telling.
//!
//! # Session-scoped injection, not a file in the user's repo
//!
//! Both CLIs can be pointed at a configuration for one session only:
//!
//! | harness | mechanism |
//! | :-- | :-- |
//! | Claude Code | `--plugin-dir <dir>` appended to the argv |
//! | opencode | `OPENCODE_CONFIG=<file>` in the environment |
//! | opencode v2 | the same variable, pointing at `opencode.v2.json` (#695) |
//! | Hermes | an MCP entry in `<root>/profiles/skein/config.yaml` (#626) |
//!
//! Hermes has no session-scoped switch, so its row is the exception: the
//! entry lives in a file, and is **not** session-scoped. It sits only in
//! Skein's own profile `skein` (created on first spawn), and the entry
//! interpolates the `SKEIN_REVIEW_*` variables, so a stale file points at
//! nothing once Skein is closed. The user's root config and their own
//! profiles are never written without their consent (#627). This is why
//! [`injection_for`] stays empty for Hermes: the work is done by
//! `hermes_profile::prepare` from the spawn path, which also reports
//! `injected`.
//!
//! Skein ships the bundle they point at as a Tauri resource, so nothing
//! is ever written into the worktree. That is not merely tidier — a
//! `.mcp.json` in the worktree would land in the review's own diff,
//! would need a `.git/info/exclude` entry, would make Claude Code ask
//! the user to approve the server on first run, and would still be
//! sitting there pointing at a dead port after the room was archived.
//! With nothing per-room on disk, that last problem cannot occur: the
//! port and the token reach the harness through the environment, and
//! both die with the process that minted them.
//!
//! # Both mechanisms are additive
//!
//! Verified against both CLIs before this was built, because a
//! mechanism that silently replaced the user's own configuration would
//! be disqualifying:
//!
//! - `OPENCODE_CONFIG` is **merged**, between the user's global config
//!   and the project's. The user's providers and credentials survive
//!   intact, and a repo's own `opencode.json` still wins over ours —
//!   which is the right way round.
//! - `--plugin-dir` is **additive**. Installed plugins and connectors
//!   all still load; the documented shadowing rule is same-name-only,
//!   so the only exposure is a user plugin literally named `skein`.
//!
//! Additive is still not the same as *known about*, which is why
//! [`HarnessConfigStatus`] exists and the Settings panel renders it
//! with a switch (#215 E3).
//!
//! # No endpoint, no injection
//!
//! [`injection_for`] takes `agent`, and returns nothing without it. The
//! configs interpolate `${SKEIN_REVIEW_URL}` / `{env:SKEIN_REVIEW_URL}`
//! from the environment, and those variables are set only when the
//! agent API actually bound (#213). Injecting anyway would register an
//! MCP server whose URL is the literal string `${SKEIN_REVIEW_URL}` and
//! hand the agent a connection error instead of an absence.
//!
//! # The Claude plugin also carries a permission hook (#86)
//!
//! `hooks/hooks.json` at the plugin root registers a `PermissionRequest`
//! command hook that POSTs its own JSON payload to
//! `${SKEIN_REVIEW_URL%/mcp}/api/harness/permission` and always exits 0
//! — a hook failure must never fail the harness turn. Same story as the
//! MCP config above: session-scoped by the environment it reads,
//! additive (Claude Code loads plugin hooks alongside any the user
//! already has), and nothing lands in the worktree. opencode has no
//! hook mechanism to match; its equivalent signal is the
//! `permission.asked` / `question.asked` events on its own `/event`
//! stream (`harness_events_opencode.rs`).

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::agent_endpoint::HarnessIdentity;
use crate::harness_kind::HarnessKind;
use crate::spawn_settings::SpawnSettings;

/// The environment variable opencode reads a custom config path from.
///
/// Public because `pty.rs` has to treat it as reserved *while we are
/// writing it* — see [`Injection::env`].
pub const OPENCODE_CONFIG_VAR: &str = "OPENCODE_CONFIG";

/// Claude Code's env-var form of `--plugin-dir`, set for a Claude
/// harness's post-exit shell (#318) so a `claude` typed there loads the
/// plugin too.
pub const CLAUDE_PLUGIN_DIRS_VAR: &str = "CLAUDE_CODE_PLUGIN_DIRS";
/// Marker telling the plugin's `SessionStart` hook the plugin arrived via
/// [`CLAUDE_PLUGIN_DIRS_VAR`], so it can keep it out of nested `claude`
/// runs started through the Bash tool.
pub const CLAUDE_PLUGIN_VIA_ENV_VAR: &str = "SKEIN_CLAUDE_PLUGIN_VIA_ENV";

/// Append `ours` to the user's own `CLAUDE_CODE_PLUGIN_DIRS` value,
/// using the platform path-list separator, without duplicating it.
pub fn merge_plugin_dirs(existing: Option<&str>, ours: &str) -> String {
    let sep = if cfg!(windows) { ';' } else { ':' };
    match existing.map(str::trim).filter(|e| !e.is_empty()) {
        None => ours.to_owned(),
        Some(e) if e.split(sep).any(|part| part == ours) => e.to_owned(),
        Some(e) => format!("{e}{sep}{ours}"),
    }
}

/// Where the shipped bundle lives inside the resource directory, and
/// the two entry points inside it. Kept as constants because
/// `tauri.conf.json` names the same paths and the two have to agree.
const BUNDLE_DIR: &str = "harness-config";
const CLAUDE_PLUGIN_SUBDIR: &str = "claude-plugin";
/// The file whose presence proves the plugin directory survived
/// bundling. A plugin without its manifest is not a plugin, and
/// dot-directories are exactly what a resource glob tends to drop.
const CLAUDE_PLUGIN_MANIFEST: &str = ".claude-plugin/plugin.json";
const OPENCODE_CONFIG_FILE: &str = "opencode/opencode.json";
/// The v2-native twin of [`OPENCODE_CONFIG_FILE`] (#695): same server, but
/// under `mcp.servers` and with `codemode: false`, which v1's strict schema
/// would reject. Without it v2 offers the tools only inside its `execute`
/// tool.
const OPENCODE_CONFIG_V2_FILE: &str = "opencode/opencode.v2.json";
/// Hermes hook scripts (#625). Hermes runs a hook without a shell, so
/// the Windows command is the `.py` and macOS/Linux is `sh <the .sh>`.
const HERMES_HOOK_PY_FILE: &str = "hermes/skein-hook.py";
const HERMES_HOOK_SH_FILE: &str = "hermes/skein-hook.sh";

/// The resolved bundle. Held as managed state, resolved once in
/// `setup()`.
#[derive(Debug, Clone, Default)]
pub struct HarnessConfig {
    /// The Claude Code plugin directory, when its manifest was found.
    claude_plugin: Option<PathBuf>,
    /// The opencode config file, when it was found.
    opencode_config: Option<PathBuf>,
    /// The opencode v2 config file (#695), when it was found.
    opencode_config_v2: Option<PathBuf>,
    /// The Hermes hook script for Windows (#625), when it was found.
    hermes_hook_py: Option<PathBuf>,
    /// The Hermes hook script for macOS/Linux (#625), when it was found.
    hermes_hook_sh: Option<PathBuf>,
    /// Why any is missing. A packaging mistake is silent otherwise:
    /// the agent simply has no review tools and nothing says why
    /// (#176).
    error: Option<String>,
}

/// Which opencode config file a spawn gets (#695). The two files differ in
/// shape, and v1 rejects v2's keys, so the choice follows the spawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpencodeConfigShape {
    /// opencode 1.x, and a post-exit shell: `opencode.json`.
    V1,
    /// The v2 serve sidecar and the TUI bound to it: `opencode.v2.json`.
    V2,
}

/// What Skein adds to one spawn.
///
/// Split by *where it goes* rather than by harness kind, because the
/// spawn path applies the two halves in different places: `args` before
/// the command is built, `env` inside `apply_env` after the user's own
/// additions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Injection {
    /// Appended to the argv.
    pub args: Vec<String>,
    /// Forced into the environment. These keys are reserved *for this
    /// spawn* — the user is told they were ignored rather than having
    /// them silently overwritten — but only while we are actually
    /// writing them, so turning the injection off in Settings hands the
    /// key back.
    pub env: Vec<(String, String)>,
}

impl Injection {
    pub fn is_empty(&self) -> bool {
        self.args.is_empty() && self.env.is_empty()
    }
}

/// What the Settings panel renders (#215 E3).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessConfigStatus {
    /// Absolute path to the plugin directory, or `None` when it did not
    /// resolve.
    pub claude_plugin: Option<String>,
    pub opencode_config: Option<String>,
    /// The v2 twin of `opencode_config` (#695).
    pub opencode_config_v2: Option<String>,
    pub error: Option<String>,
    /// The flag Skein appends for Claude Code, spelled out so the panel
    /// shows the argument rather than describing it.
    pub claude_flag: String,
    /// The variable set for a Claude harness's post-exit shell (#318).
    pub claude_shell_var: String,
    pub opencode_var: String,
    /// Skein's own Hermes profile (#626).
    pub hermes_profile: String,
    /// The Hermes root that profile lives under, when it resolves.
    pub hermes_root: Option<String>,
}

impl HarnessConfig {
    /// #215: the shipped Claude Code plugin and opencode config that teach
    /// the agent CLIs about the review API, resolved once from
    /// `Paths::resource_dir` (the directory does not move while the app
    /// runs). Never fatal: a bundle that failed to package costs the agent
    /// its review tools, which the Settings pane reports rather than
    /// leaving as a mystery (#176).
    pub fn from_paths(paths: &crate::paths::Paths) -> Self {
        match &paths.resource_dir {
            Ok(dir) => Self::resolve(dir),
            Err(e) => {
                tracing::error!(error = %e, "harness config: no resource dir");
                Self::unavailable(&format!("resource directory unavailable: {e}"))
            }
        }
    }

    /// Resolve the bundle out of the app's resource directory
    /// (`Paths::resource_dir`).
    ///
    /// Never fails the boot: a missing bundle costs the agent its
    /// review tools, which is worse than nothing but much better than
    /// an app that will not start.
    pub fn resolve(resource_dir: &Path) -> Self {
        let root = resource_dir.join(BUNDLE_DIR);
        let plugin = root.join(CLAUDE_PLUGIN_SUBDIR);
        let opencode = root.join(OPENCODE_CONFIG_FILE);

        let found = |rel: &str, missing: &mut Vec<String>| {
            let path = root.join(rel);
            if path.is_file() {
                Some(path)
            } else {
                missing.push(path.display().to_string().replace('\\', "/"));
                None
            }
        };

        let mut missing = Vec::new();
        let claude_plugin = if plugin.join(CLAUDE_PLUGIN_MANIFEST).is_file() {
            Some(plugin)
        } else {
            missing.push(format!(
                "{}/{CLAUDE_PLUGIN_MANIFEST}",
                plugin.display().to_string().replace('\\', "/")
            ));
            None
        };
        let opencode_config = if opencode.is_file() {
            Some(opencode)
        } else {
            missing.push(opencode.display().to_string().replace('\\', "/"));
            None
        };

        let opencode_config_v2 = found(OPENCODE_CONFIG_V2_FILE, &mut missing);

        let hermes_hook_py = found(HERMES_HOOK_PY_FILE, &mut missing);
        let hermes_hook_sh = found(HERMES_HOOK_SH_FILE, &mut missing);

        let error = if missing.is_empty() {
            None
        } else {
            Some(format!(
                "harness config bundle incomplete — not found: {}",
                missing.join(", ")
            ))
        };
        if let Some(ref e) = error {
            tracing::error!(error = %e, "harness config: bundle did not resolve");
        } else {
            tracing::info!(root = %root.display(), "harness config: bundle resolved");
        }

        Self {
            claude_plugin,
            opencode_config,
            opencode_config_v2,
            hermes_hook_py,
            hermes_hook_sh,
            error,
        }
    }

    /// A bundle that could not even be looked for, because the resource
    /// directory itself did not resolve. Distinct from "looked, and the
    /// files are missing" so the Settings pane can say which.
    pub fn unavailable(error: &str) -> Self {
        Self {
            claude_plugin: None,
            opencode_config: None,
            opencode_config_v2: None,
            hermes_hook_py: None,
            hermes_hook_sh: None,
            error: Some(error.to_owned()),
        }
    }

    /// The shipped Claude Code plugin directory, when it resolved.
    ///
    /// #246's agent probe passes the same `--plugin-dir` the spawn
    /// does, so an agent shipped by Skein's own plugin appears in the
    /// picker under the namespace the CLI would give it (`skein:<name>`)
    /// rather than being a name the list omits and the spawn accepts.
    pub fn claude_plugin_dir(&self) -> Option<&Path> {
        self.claude_plugin.as_deref()
    }

    /// The opencode config for `shape`. A v2 spawn whose v2 file is missing
    /// falls back to the v1 file (still connects, tools only via Code Mode).
    fn opencode_file(&self, shape: OpencodeConfigShape) -> Option<&PathBuf> {
        match shape {
            OpencodeConfigShape::V1 => self.opencode_config.as_ref(),
            OpencodeConfigShape::V2 => self.opencode_config_v2.as_ref().or_else(|| {
                if self.opencode_config.is_some() {
                    tracing::warn!(
                        "harness config: opencode v2 config missing, using the v1 file; \
                         MCP tools stay behind Code Mode"
                    );
                }
                self.opencode_config.as_ref()
            }),
        }
    }

    /// The Hermes hook script for Windows (#625), when it resolved.
    pub fn hermes_hook_py(&self) -> Option<&Path> {
        self.hermes_hook_py.as_deref()
    }

    /// The Hermes hook script for macOS/Linux (#625), when it resolved.
    pub fn hermes_hook_sh(&self) -> Option<&Path> {
        self.hermes_hook_sh.as_deref()
    }

    pub fn status(&self, hermes_root: Option<PathBuf>) -> HarnessConfigStatus {
        HarnessConfigStatus {
            claude_plugin: self.claude_plugin.as_ref().map(|p| p.display().to_string()),
            opencode_config: self
                .opencode_config
                .as_ref()
                .map(|p| p.display().to_string()),
            opencode_config_v2: self
                .opencode_config_v2
                .as_ref()
                .map(|p| p.display().to_string()),
            error: self.error.clone(),
            claude_flag: "--plugin-dir".to_owned(),
            claude_shell_var: CLAUDE_PLUGIN_DIRS_VAR.to_owned(),
            opencode_var: OPENCODE_CONFIG_VAR.to_owned(),
            hermes_profile: crate::hermes_profile::SKEIN_PROFILE.to_owned(),
            hermes_root: hermes_root.map(|p| p.display().to_string()),
        }
    }
}

/// Whether `program` really is the CLI this kind is about.
///
/// The kind and the argv can legitimately disagree: a harness whose
/// child exited offers "press Enter for shell", which records the shell as
/// the harness's launch mode (#752) while the record stays `claude`, so the
/// argv spawned is the shell's. Appending `--plugin-dir` to a shell
/// would break the spawn outright, so this is a correctness gate and
/// not a tidiness one.
///
/// Compared on the file stem, because the argv may carry a path
/// (`/opt/homebrew/bin/claude`) or a Windows extension
/// (`claude.cmd`) — and on Windows, case-insensitively.
pub fn program_is(program: &str, expected: &str) -> bool {
    let stem = Path::new(program)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(program);
    if cfg!(windows) {
        stem.eq_ignore_ascii_case(expected)
    } else {
        stem == expected
    }
}

/// What to inject for one harness.
///
/// `kind` comes from the harness record and decides *which* CLI's
/// mechanism applies; `program` is the argv's head and decides whether
/// that CLI is actually the thing being spawned. Both have to agree.
/// `opencode` picks which opencode config file is used (#695).
pub fn injection_for(
    kind: HarnessKind,
    program: &str,
    config: Option<&HarnessConfig>,
    settings: &SpawnSettings,
    agent: Option<&HarnessIdentity>,
    opencode: OpencodeConfigShape,
) -> Injection {
    // The record says `claude` but the argv says `bash`: the user
    // swapped the command, and Skein's configuration for a program that
    // is not running would at best be noise and at worst a broken
    // spawn.
    let program_matches = kind.program().is_some_and(|p| program_is(program, p));
    // No live endpoint means the config would interpolate a variable
    // that is not set — see the module docs.
    if agent.is_none() {
        return Injection::default();
    }
    let Some(config) = config else {
        return Injection::default();
    };
    if !program_matches {
        // The one exception (#318): a Claude harness's post-exit shell.
        // A `claude` typed there must still load the plugin, but the
        // shell takes no `--plugin-dir`, so it goes in the environment.
        if kind == HarnessKind::Claude
            && settings.inject_claude_plugin
            && let Some(dir) = config.claude_plugin.as_ref()
        {
            return Injection {
                args: Vec::new(),
                env: vec![
                    (CLAUDE_PLUGIN_DIRS_VAR.to_owned(), dir.display().to_string()),
                    (CLAUDE_PLUGIN_VIA_ENV_VAR.to_owned(), "1".to_owned()),
                ],
            };
        }
        // Likewise opencode's (#517): its injection is already purely
        // environmental, so the shell gets the same `OPENCODE_CONFIG`.
        if kind == HarnessKind::Opencode
            && settings.inject_opencode_config
            && let Some(file) = config.opencode_file(opencode)
        {
            return Injection {
                args: Vec::new(),
                env: vec![(OPENCODE_CONFIG_VAR.to_owned(), file.display().to_string())],
            };
        }
        return Injection::default();
    }
    match kind {
        HarnessKind::Claude if settings.inject_claude_plugin => config
            .claude_plugin
            .as_ref()
            .map_or_else(Injection::default, |dir| Injection {
                args: vec!["--plugin-dir".to_owned(), dir.display().to_string()],
                env: Vec::new(),
            }),
        HarnessKind::Opencode if settings.inject_opencode_config => config
            .opencode_file(opencode)
            .map_or_else(Injection::default, |file| Injection {
                args: Vec::new(),
                env: vec![(OPENCODE_CONFIG_VAR.to_owned(), file.display().to_string())],
            }),
        // Hermes' injection lives in its profile file, not here (#626):
        // `hermes_profile::prepare` runs from the spawn and reports
        // `injected` itself. Claude/opencode with their own injection
        // switched off, plus copilot, byoh and files, which reach no review API at all:
        // gh-copilot has no MCP configuration Skein can inject, a shell
        // is not an agent, and `files` never spawns anything.
        _ => Injection::default(),
    }
}

/// The status line wrapper plan for one Claude spawn (#900), or `None`.
///
/// Same condition as `--plugin-dir` in [`injection_for`]: a real `claude`
/// (never the post-exit shell), the Claude injection switched on, a bound
/// agent identity and a resolved plugin directory that actually contains
/// the wrapper. Reads the user's own settings files for their status line
/// (`CLAUDE_CONFIG_DIR` or `~/.claude`, plus `cwd/.claude`); never fails.
pub fn statusline_plan(
    kind: HarnessKind,
    program: &str,
    config: Option<&HarnessConfig>,
    settings: &SpawnSettings,
    agent: Option<&HarnessIdentity>,
    cwd: &Path,
) -> Option<statusline::StatuslinePlan> {
    let is_claude =
        kind == HarnessKind::Claude && kind.program().is_some_and(|p| program_is(program, p));
    if !is_claude || !settings.inject_claude_plugin || agent.is_none() {
        return None;
    }
    let script = config?
        .claude_plugin
        .as_ref()?
        .join(statusline::WRAPPER_RELATIVE);
    if !script.is_file() {
        tracing::warn!(script = %script.display(), "harness config: status line wrapper missing");
        return None;
    }
    let user = statusline::read_user_statusline(
        cwd,
        std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from),
        crate::spawn_env::state::home_dir(),
    );
    Some(statusline::StatuslinePlan { script, user })
}

/// Claude Code arguments that come from Skein's own Settings rather
/// than from [`injection_for`]'s review-API plumbing.
///
/// Kept out of [`Injection`] on purpose: the spawn reports a non-empty
/// injection as "review tools injected" to the #238 nudge gate, and a
/// scroll preference proves nothing about that. `--settings` outranks
/// the user's own Claude Code settings, which is why the switch is off
/// by default. Same kind-and-program gate as `injection_for`; a
/// `claude` typed in the post-exit shell goes without, since
/// `--settings` has no environment form to hand the shell instead.
///
/// One `--settings` flag carries everything: the wheel key and, from
/// `statusline` (see [`statusline_plan`]), Skein's status line wrapper.
pub fn claude_settings_args(
    kind: HarnessKind,
    program: &str,
    settings: &SpawnSettings,
    statusline: Option<&statusline::StatuslinePlan>,
) -> Vec<String> {
    let is_claude =
        kind == HarnessKind::Claude && kind.program().is_some_and(|p| program_is(program, p));
    if !is_claude {
        return Vec::new();
    }
    statusline::settings_json(settings.disable_claude_wheel_acceleration, statusline)
        .map_or_else(Vec::new, |json| vec!["--settings".to_owned(), json])
}

pub mod statusline;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod v2_tests;
