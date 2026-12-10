//! The Windows half of the `skein` command (#397): a `.cmd` shim in a
//! per-profile folder under `%LOCALAPPDATA%`, and that folder's entry in
//! the user `PATH` (`HKCU\Environment`), followed by the settings-change
//! broadcast that makes new terminals notice.
//!
//! The registry sits behind [`UserPathStore`], so the install and
//! uninstall flows are tested against a fake and no test touches HKCU.

use std::path::Path;

use skein_winnotify::UserPath;

/// Line 2 of every script written here; how a file is known to be ours.
pub(super) const MARKER: &str = "rem skein-cli-shim v1";

/// The user `PATH` and the broadcast that follows a change to it.
pub(super) trait UserPathStore {
    /// The raw stored value; `None` when there is none yet.
    fn read(&self) -> Result<Option<UserPath>, String>;
    fn write(&self, path: &UserPath) -> Result<(), String>;
    /// Tell running programs the environment changed; false when
    /// nobody answered in time (a new terminal still reads the registry).
    fn broadcast(&self) -> bool;
}

/// The real thing, over `skein-winnotify`.
pub(super) struct RegistryStore;

impl UserPathStore for RegistryStore {
    fn read(&self) -> Result<Option<UserPath>, String> {
        skein_winnotify::read_user_path().map_err(|e| format!("reading the user PATH: {e}"))
    }

    fn write(&self, path: &UserPath) -> Result<(), String> {
        skein_winnotify::write_user_path(path).map_err(|e| format!("writing the user PATH: {e}"))
    }

    fn broadcast(&self) -> bool {
        skein_winnotify::broadcast_environment_change()
    }
}

/// Variables whose value may stand in for the front of the exe path,
/// most specific first.
const ENV_PREFIXES: [&str; 3] = ["LOCALAPPDATA", "APPDATA", "USERPROFILE"];

/// The exe path as it is written into the script. cmd reads a `.cmd` in
/// the OEM code page, so a non-ASCII profile folder would be garbled;
/// a leading part equal to one of [`ENV_PREFIXES`] (case-insensitive,
/// whole components) becomes `%NAME%`, expanded when the script runs.
/// A `%` in the literal remainder is doubled, not the inserted `%NAME%`.
fn exe_for_script(exe: &str, env: &[(&str, &str)]) -> String {
    for name in ENV_PREFIXES {
        let Some((_, value)) = env.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) else {
            continue;
        };
        let value = value.trim_end_matches(['\\', '/']);
        let Some(head) = exe.get(..value.len()) else {
            continue;
        };
        let rest = &exe[value.len()..];
        if !value.is_empty()
            && head.eq_ignore_ascii_case(value)
            && (rest.is_empty() || rest.starts_with('\\'))
        {
            return format!("%{name}%{}", rest.replace('%', "%%"));
        }
    }
    exe.replace('%', "%%")
}

/// The batch file, CRLF throughout. `%~f1` resolves a relative path
/// against the caller's cwd and strips its quotes; a trailing `\` gets a
/// `.` so the quoted argument never ends in `\"`; `start ""` keeps cmd
/// from waiting on the GUI app. Nothing derived from the user or the exe
/// sits inside a parenthesised block.
pub(super) fn cmd_script(command: &str, exe: &str, env: &[(&str, &str)]) -> String {
    let exe = exe_for_script(exe, env);
    let lines = [
        "@echo off".to_owned(),
        MARKER.to_owned(),
        "rem Installed by Skein (Settings -> Command line), and removed from there.".to_owned(),
        format!(
            "rem {command} [path] opens a folder in Skein; with no path it just brings Skein forward."
        ),
        r#"if "%~1"=="" goto bare"#.to_owned(),
        r#"if not exist "%~f1" goto missing"#.to_owned(),
        "setlocal".to_owned(),
        r#"set "target=%~f1""#.to_owned(),
        r#"if "%target:~-1%"=="\" set "target=%target%.""#.to_owned(),
        format!(r#"start "" "{exe}" "%target%""#),
        "exit /b 0".to_owned(),
        ":bare".to_owned(),
        format!(r#"start "" "{exe}""#),
        "exit /b 0".to_owned(),
        ":missing".to_owned(),
        format!(r#"echo {command}: no such file or directory: "%~1" 1>&2"#),
        "exit /b 1".to_owned(),
    ];
    let mut script = lines.join("\r\n");
    script.push_str("\r\n");
    script
}

/// How two PATH entries are compared: case-insensitively, ignoring
/// surrounding quotes and trailing backslashes. Empty stays empty.
fn normalize(entry: &str) -> String {
    entry
        .trim()
        .trim_matches('"')
        .trim_end_matches(['\\', '/'])
        .to_lowercase()
}

fn is_entry(entry: &str, dir: &str) -> bool {
    let entry = normalize(entry);
    !entry.is_empty() && entry == normalize(dir)
}

/// Whether `dir` is one of `value`'s entries.
pub(super) fn path_contains(value: &str, dir: &str) -> bool {
    value.split(';').any(|entry| is_entry(entry, dir))
}

/// `value` with `dir` appended, or `None` when it is already there.
pub(super) fn path_with(value: &str, dir: &str) -> Option<String> {
    if path_contains(value, dir) {
        return None;
    }
    if value.split(';').all(|entry| entry.trim().is_empty()) {
        return Some(dir.to_owned());
    }
    Some(format!("{};{dir}", value.trim_end_matches(';')))
}

/// `value` without any entry for `dir`, or `None` when it has none.
pub(super) fn path_without(value: &str, dir: &str) -> Option<String> {
    if !path_contains(value, dir) {
        return None;
    }
    let kept: Vec<&str> = value
        .split(';')
        .filter(|entry| !is_entry(entry, dir))
        .collect();
    Some(kept.join(";"))
}

/// Whether the user `PATH` has `dir`; `None` when it can't be read.
pub(super) fn on_path(store: &dyn UserPathStore, dir: &Path) -> Option<bool> {
    let current = store.read().ok()?;
    let value = current.map(|p| p.value).unwrap_or_default();
    Some(path_contains(&value, &dir.to_string_lossy()))
}

/// The `PATH` value `edit` would write for `dir`, or `None` when it
/// needs no change. Reads only; an unreadable `PATH` is an error.
fn planned_path(
    store: &dyn UserPathStore,
    dir: &Path,
    edit: fn(&str, &str) -> Option<String>,
) -> Result<Option<UserPath>, String> {
    let current = store.read()?;
    let (value, expand) = current.map_or((String::new(), true), |p| (p.value, p.expand));
    Ok(edit(&value, &dir.to_string_lossy()).map(|value| UserPath { value, expand }))
}

/// Write the script and make sure `dir` is on the user `PATH`,
/// broadcasting only when `PATH` changed. Idempotent. The caller has
/// already refused a foreign file. The `PATH` is read first, so one that
/// can't be read changes nothing.
pub(super) fn install(
    store: &dyn UserPathStore,
    dir: &Path,
    file: &Path,
    script: &str,
) -> Result<(), String> {
    let planned = planned_path(store, dir, path_with)?;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::write(file, script).map_err(|e| format!("{}: {e}", file.display()))?;
    if let Some(path) = planned {
        store.write(&path)?;
        store.broadcast();
    }
    Ok(())
}

/// Remove the script (only one carrying [`MARKER`]), its `PATH` entry
/// and the folder when nothing else is in it. A foreign file is left
/// alone, and so is the `PATH`. True when anything was removed.
pub(super) fn uninstall(
    store: &dyn UserPathStore,
    dir: &Path,
    file: &Path,
) -> Result<bool, String> {
    let ours = match std::fs::read_to_string(file) {
        Ok(existing) if existing.lines().nth(1) == Some(MARKER) => true,
        Ok(_) => return Ok(false),
        Err(_) if file.exists() => return Ok(false),
        Err(_) => false,
    };
    let planned = planned_path(store, dir, path_without)?;
    if ours {
        std::fs::remove_file(file).map_err(|e| format!("{}: {e}", file.display()))?;
    }
    // Fails when the folder holds anything else; that is the intent.
    let _ = std::fs::remove_dir(dir);
    let changed = planned.is_some();
    if let Some(path) = planned {
        store.write(&path)?;
        store.broadcast();
    }
    Ok(ours || changed)
}

#[cfg(test)]
mod tests;
