//! What the keys of a `.claude/settings*.json` bring.

use std::path::Path;

use serde_json::{Map, Value};
use skein_proto::folder_trust::BringsKind;

use super::read::Scan;
use super::{Found, read_object};

/// Said of a value whose shape is not the one known: it is still listed.
pub(super) const UNKNOWN: &str = "unrecognised shape";

/// Keys that name a command Claude runs.
const HELPERS: [&str; 9] = [
    "apiKeyHelper",
    "awsAuthRefresh",
    "awsCredentialExport",
    "gcpAuthRefresh",
    "otelHeadersHelper",
    "proxyAuthHelper",
    "statusLine",
    "subagentStatusLine",
    "fileSuggestion",
];

/// Keys with a rule of their own, besides [`HELPERS`] and [`OTHER`].
const RULED: [&str; 5] = [
    "hooks",
    "env",
    "permissions",
    "enabledPlugins",
    "extraKnownMarketplaces",
];

/// Keys listed under "other" when present.
const OTHER: [&str; 10] = [
    "sandbox",
    "agent",
    "outputStyle",
    "defaultShell",
    "autoMemoryDirectory",
    "plansDirectory",
    "disableAllHooks",
    "enableAllProjectMcpServers",
    "enabledMcpjsonServers",
    "worktree",
];

/// Keys that bring nothing: `$schema` only names the file's JSON schema.
const IGNORED: [&str; 1] = ["$schema"];

/// Keys no rule knows are added to `unknown` as `(key, source)`, for the
/// caller to list after every known item.
pub(super) fn inspect(
    scan: &mut Scan,
    found: &mut Found,
    unknown: &mut Vec<(String, String)>,
    root: &Path,
    name: &str,
) {
    let Some((value, source)) = read_object(scan, root, &[".claude", name]) else {
        return;
    };
    let Some(settings) = value.as_object() else {
        return;
    };
    if let Some(hooks) = settings.get("hooks") {
        hooks_items(found, hooks, &source);
    }
    helpers(found, settings, &source);
    env(found, settings, &source);
    permissions(found, settings, &source);
    plugins(found, settings, &source);
    for key in OTHER {
        if let Some(value) = settings.get(key) {
            let detail = match value {
                Value::String(s) => Some(s.clone()),
                Value::Bool(_) | Value::Number(_) => Some(value.to_string()),
                _ => None,
            };
            found.push(BringsKind::Other, key, detail.as_deref(), &source);
        }
    }
    // A key this build does not know may still run a command: name it, without
    // its value, which may be a secret.
    for (key, value) in settings {
        let key = key.as_str();
        let known = RULED.contains(&key)
            || HELPERS.contains(&key)
            || OTHER.contains(&key)
            || IGNORED.contains(&key);
        if !known && !value.is_null() {
            unknown.push((key.to_owned(), source.clone()));
        }
    }
}

/// A string field followed by the string form of each of its `args`.
pub(super) fn command_line(command: &str, object: &Value) -> String {
    let mut line = command.to_owned();
    for arg in object
        .get("args")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        line.push(' ');
        match arg.as_str() {
            Some(s) => line.push_str(s),
            None => line.push_str(&arg.to_string()),
        }
    }
    line
}

fn hooks_items(found: &mut Found, hooks: &Value, source: &str) {
    let unknown = |found: &mut Found, label: &str| {
        found.push(BringsKind::Hooks, label, Some(UNKNOWN), source);
    };
    let Some(events) = hooks.as_object() else {
        unknown(found, "hooks");
        return;
    };
    for (event, groups) in events {
        let Some(groups) = groups.as_array() else {
            unknown(found, event);
            continue;
        };
        for group in groups {
            let matcher = group.get("matcher").and_then(Value::as_str);
            let label = match matcher.filter(|m| !m.is_empty()) {
                Some(matcher) => format!("{event} ({matcher})"),
                None => event.clone(),
            };
            let Some(inner) = group.get("hooks").and_then(Value::as_array) else {
                unknown(found, &label);
                continue;
            };
            for hook in inner {
                let text = |key| hook.get(key).and_then(Value::as_str);
                let detail = if let Some(command) = text("command") {
                    command_line(command, hook)
                } else if let Some(url) = text("url") {
                    url.to_owned()
                } else if let Some(kind) = text("type") {
                    format!("{kind} hook")
                } else {
                    UNKNOWN.to_owned()
                };
                found.push(BringsKind::Hooks, &label, Some(&detail), source);
            }
        }
    }
}

fn helpers(found: &mut Found, settings: &Map<String, Value>, source: &str) {
    for key in HELPERS {
        let Some(value) = settings.get(key).filter(|v| !v.is_null()) else {
            continue;
        };
        let detail = match value {
            Value::String(command) => command.clone(),
            _ => match value.get("command").and_then(Value::as_str) {
                Some(command) => command_line(command, value),
                None => UNKNOWN.to_owned(),
            },
        };
        found.push(BringsKind::Helpers, key, Some(&detail), source);
    }
}

/// Names only: a value never becomes part of an item.
fn env(found: &mut Found, settings: &Map<String, Value>, source: &str) {
    match settings.get("env") {
        None | Some(Value::Null) => {}
        Some(Value::Object(vars)) => {
            for name in vars.keys() {
                found.push(BringsKind::Env, name, None, source);
            }
        }
        Some(_) => found.push(BringsKind::Env, "env", Some(UNKNOWN), source),
    }
}

fn permissions(found: &mut Found, settings: &Map<String, Value>, source: &str) {
    let kind = || BringsKind::PreApproved;
    let permissions = match settings.get("permissions") {
        None | Some(Value::Null) => return,
        Some(Value::Object(permissions)) => permissions,
        Some(_) => {
            found.push(kind(), "permissions", Some(UNKNOWN), source);
            return;
        }
    };
    for (key, label) in [
        ("allow", None),
        ("additionalDirectories", Some("additional directory")),
    ] {
        let Some(value) = permissions.get(key) else {
            continue;
        };
        let Some(entries) = value.as_array() else {
            found.push(kind(), key, Some(UNKNOWN), source);
            continue;
        };
        for entry in entries {
            match (entry.as_str(), label) {
                (Some(rule), None) => found.push(kind(), rule, None, source),
                (Some(path), Some(label)) => found.push(kind(), label, Some(path), source),
                (None, _) => found.push(kind(), key, Some(UNKNOWN), source),
            }
        }
    }
    if let Some(mode) = permissions.get("defaultMode") {
        let mode = mode.as_str().unwrap_or(UNKNOWN);
        found.push(kind(), "default mode", Some(mode), source);
    }
}

fn plugins(found: &mut Found, settings: &Map<String, Value>, source: &str) {
    for (key, prefix) in [
        ("enabledPlugins", ""),
        ("extraKnownMarketplaces", "marketplace "),
    ] {
        match settings.get(key) {
            None | Some(Value::Null) => {}
            Some(Value::Object(entries)) => {
                for (name, value) in entries {
                    if key == "enabledPlugins" && value == &Value::Bool(false) {
                        continue;
                    }
                    let label = format!("{prefix}{name}");
                    found.push(BringsKind::Plugins, &label, None, source);
                }
            }
            Some(_) => found.push(BringsKind::Plugins, key, Some(UNKNOWN), source),
        }
    }
}
