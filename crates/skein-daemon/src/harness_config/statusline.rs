//! The Skein status line wrapper for Claude Code (#900).
//!
//! Claude Code pipes a JSON document (model, context, `rate_limits`, ...)
//! into the user's `statusLine` command. Skein wants the `rate_limits`
//! part, so every Skein-spawned Claude harness runs
//! `claude-plugin/statusline/skein-statusline.sh` instead, which forwards
//! that JSON to the daemon and runs the user's own status line command
//! unchanged.
//!
//! A plugin cannot define `statusLine`, so it goes in through
//! `--settings`, per session, nothing written to disk. That layer
//! REPLACES the user's whole `statusLine` object, which is why the user's
//! own is resolved here at spawn and handed to the wrapper in
//! `SKEIN_USER_STATUSLINE`.
//!
//! Precedence of the layers, highest first: managed, command line,
//! project local (`.claude/settings.local.json`), project
//! (`.claude/settings.json`), user (`<CLAUDE_CONFIG_DIR or ~/.claude>/
//! settings.json`). Managed settings are out of scope: they sit above
//! `--settings`, so Claude Code applies them over ours regardless.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// Where the wrapper lives, relative to the Claude plugin directory.
pub const WRAPPER_RELATIVE: &str = "statusline/skein-statusline.sh";

/// The variable the wrapper reads the user's own command from.
pub const USER_STATUSLINE_VAR: &str = "SKEIN_USER_STATUSLINE";

/// The user's own `statusLine`, as far as Skein keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserStatusLine {
    pub command: String,
    pub padding: Option<Value>,
    pub refresh_interval: Option<Value>,
}

/// What a Claude spawn needs for the status line: the wrapper script and
/// the user's own status line, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatuslinePlan {
    pub script: PathBuf,
    pub user: Option<UserStatusLine>,
}

impl StatuslinePlan {
    /// The value for `SKEIN_USER_STATUSLINE`; `None` means remove it.
    pub fn user_command(&self) -> Option<&str> {
        self.user.as_ref().map(|u| u.command.as_str())
    }
}

/// The first usable `statusLine` among settings file contents given in
/// precedence order (`None` = file missing or unreadable). A usable one
/// has `type == "command"` and a non-empty `command`; anything else,
/// unparseable files included, is skipped. A higher layer that has a
/// `statusLine` of another type does not shadow a lower command one: the
/// wrapper can only run commands, so the lower one is the best we have.
pub fn resolve_user_statusline<S: AsRef<str>>(layers: &[Option<S>]) -> Option<UserStatusLine> {
    layers.iter().flatten().find_map(|text| {
        let doc: Value = serde_json::from_str(text.as_ref()).ok()?;
        let line = doc.get("statusLine")?;
        if line.get("type")?.as_str()? != "command" {
            return None;
        }
        let command = line.get("command")?.as_str()?;
        if command.trim().is_empty() {
            return None;
        }
        Some(UserStatusLine {
            command: command.to_owned(),
            padding: line.get("padding").cloned(),
            refresh_interval: line.get("refreshInterval").cloned(),
        })
    })
}

/// [`resolve_user_statusline`] over the real files for a harness in `cwd`.
/// Never fails: a missing or unreadable file is a skipped layer.
pub fn read_user_statusline(
    cwd: &Path,
    config_dir: Option<PathBuf>,
    home: Option<PathBuf>,
) -> Option<UserStatusLine> {
    let user_dir = config_dir
        .filter(|d| !d.as_os_str().is_empty())
        .or_else(|| home.map(|h| h.join(".claude")));
    let paths = [
        Some(cwd.join(".claude").join("settings.local.json")),
        Some(cwd.join(".claude").join("settings.json")),
        user_dir.map(|d| d.join("settings.json")),
    ];
    let layers: Vec<Option<String>> = paths
        .iter()
        .map(|p| p.as_ref().and_then(|p| std::fs::read_to_string(p).ok()))
        .collect();
    resolve_user_statusline(&layers)
}

/// The shell command Claude Code runs: `sh "<script>"`, the script path
/// with forward slashes (Git Bash on Windows) and the characters that are
/// special inside double quotes escaped.
fn wrapper_command(script: &Path) -> String {
    let path = script.display().to_string().replace('\\', "/");
    let mut quoted = String::with_capacity(path.len() + 2);
    for c in path.chars() {
        if matches!(c, '"' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    format!("sh \"{quoted}\"")
}

/// The single `--settings` JSON object: the wheel key when `wheel_off`,
/// the status line when `plan` is given. `None` when neither applies.
pub fn settings_json(wheel_off: bool, plan: Option<&StatuslinePlan>) -> Option<String> {
    let mut doc = Map::new();
    if wheel_off {
        // Claude Code's own wheel acceleration, switched off (#569): it
        // adds 0.3 line per wheel report under 40 ms apart, and a
        // trackpad sits right on that threshold.
        doc.insert("wheelScrollAccelerationEnabled".to_owned(), json!(false));
    }
    if let Some(plan) = plan {
        let mut line = Map::new();
        line.insert("type".to_owned(), json!("command"));
        line.insert("command".to_owned(), json!(wrapper_command(&plan.script)));
        if let Some(user) = &plan.user {
            if let Some(p) = &user.padding {
                line.insert("padding".to_owned(), p.clone());
            }
            if let Some(r) = &user.refresh_interval {
                line.insert("refreshInterval".to_owned(), r.clone());
            }
        }
        doc.insert("statusLine".to_owned(), Value::Object(line));
    }
    if doc.is_empty() {
        None
    } else {
        Some(Value::Object(doc).to_string())
    }
}

#[cfg(test)]
mod tests;
