//! Finding the adapter and checking that it is the version Skein was built
//! against (#937). The user installs it; Skein never does.

use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use crate::spawn_settings::SpawnSettings;

use super::process::{base_command, kill_now};

/// The only adapter version Skein speaks to.
pub const PINNED_ADAPTER_VERSION: &str = "0.117.0";
/// The command the npm global install provides.
pub const ADAPTER_COMMAND: &str = "claude-agent-acp";
/// What to tell the user to run.
pub const INSTALL_HINT: &str = "npm install -g @agentclientprotocol/claude-agent-acp@0.117.0";

/// How long `--version` gets before it is killed.
pub const VERSION_TIMEOUT: Duration = Duration::from_secs(10);

/// Why the adapter cannot be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AdapterError {
    /// Not on the harness `PATH` and not at the configured path.
    NotFound,
    /// Installed, but not the pinned version.
    WrongVersion { found: String },
    /// `--version` failed, timed out or printed nothing usable.
    VersionCheckFailed(String),
    /// The process could not be started.
    SpawnFailed(String),
}

impl AdapterError {
    /// A short message for the user: names the pinned version and the install
    /// command, never a local path.
    #[must_use]
    pub fn user_message(&self) -> String {
        let need = format!(
            "Structured mode needs {ADAPTER_COMMAND} {PINNED_ADAPTER_VERSION} (Node 22+). Install it with: {INSTALL_HINT}"
        );
        match self {
            Self::NotFound => format!("{ADAPTER_COMMAND} was not found. {need}"),
            Self::WrongVersion { found } => {
                format!("{ADAPTER_COMMAND} {found} is installed. {need}")
            }
            Self::VersionCheckFailed(_) => {
                format!("Could not read the version of {ADAPTER_COMMAND}. {need}")
            }
            Self::SpawnFailed(_) => format!("Could not start {ADAPTER_COMMAND}. {need}"),
        }
    }
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => write!(f, "{ADAPTER_COMMAND} not found"),
            Self::WrongVersion { found } => write!(f, "{ADAPTER_COMMAND} version {found}"),
            Self::VersionCheckFailed(why) => write!(f, "version check failed: {why}"),
            Self::SpawnFailed(why) => write!(f, "spawn failed: {why}"),
        }
    }
}

impl std::error::Error for AdapterError {}

/// The adapter program: `settings_override` when it names a file, otherwise
/// [`ADAPTER_COMMAND`] on `path`, resolved the way a PTY spawn resolves a
/// harness (PATHEXT on Windows, so the npm `.cmd` shim is found). A
/// configured path that is not absolute or does not exist is `NotFound`, never a silent
/// fallback to `PATH`.
///
/// # Errors
/// [`AdapterError::NotFound`].
pub fn locate(settings_override: Option<&str>, path: &OsStr) -> Result<PathBuf, AdapterError> {
    if let Some(custom) = settings_override.map(str::trim).filter(|s| !s.is_empty()) {
        let custom = PathBuf::from(custom);
        // Executed as given: a relative path would resolve against the
        // daemon's or the harness's working directory, so it is refused.
        return if custom.is_absolute() && custom.is_file() {
            Ok(custom)
        } else {
            Err(AdapterError::NotFound)
        };
    }
    crate::pty::resolve_program(ADAPTER_COMMAND, path)
        .map(PathBuf::from)
        .ok_or(AdapterError::NotFound)
}

/// [`locate`] with the settings' override and the `PATH` a harness spawn gets.
///
/// # Errors
/// [`AdapterError::NotFound`].
pub fn locate_for_settings(settings: &SpawnSettings) -> Result<PathBuf, AdapterError> {
    let (_, path) = crate::pty::harness_program_lookup(ADAPTER_COMMAND, settings);
    locate(settings.structured_adapter_path.as_deref(), &path)
}

/// The `claude` program for `CLAUDE_CODE_EXECUTABLE`: what a Claude harness
/// PTY spawn resolves (same merged `PATH`, same PATHEXT rule), except that a
/// Windows npm `.cmd` shim is replaced by the exe it starts, because the
/// adapter spawns the program without a shell and Node refuses shims. `None`
/// when it is not installed.
#[must_use]
pub fn resolve_claude(settings: &SpawnSettings) -> Option<PathBuf> {
    let program = crate::harness_kind::HarnessKind::Claude.program()?;
    let (resolved, _) = crate::pty::harness_program_lookup(program, settings);
    let resolved = PathBuf::from(resolved?);
    let is_shim = resolved
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"));
    if !is_shim {
        return Some(resolved);
    }
    if let Some(target) = super::shim::resolve_shim(&resolved) {
        return Some(target);
    }
    tracing::warn!(
        extension = %resolved.extension().and_then(OsStr::to_str).unwrap_or(""),
        "the claude shim could not be resolved to an executable; the adapter may fail to start it"
    );
    Some(resolved)
}

/// The first semver-looking token (`N.N.N` plus an optional suffix) in
/// `output`, with a leading `v` dropped.
#[must_use]
pub fn parse_version(output: &str) -> Option<String> {
    output
        .split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '"' | '\''))
        .map(|t| t.strip_prefix('v').unwrap_or(t))
        .map(|t| t.trim_end_matches(['.', ':']))
        .find(|t| looks_like_semver(t))
        .map(str::to_owned)
}

fn looks_like_semver(token: &str) -> bool {
    let core_len = token
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(token.len());
    let (core, rest) = token.split_at(core_len);
    let parts: Vec<&str> = core.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && (rest.is_empty()
            || (rest.starts_with(['-', '+'])
                && rest[1..]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))))
}

/// Run `program --version` and require exactly [`PINNED_ADAPTER_VERSION`].
///
/// # Errors
/// [`AdapterError::WrongVersion`], [`AdapterError::VersionCheckFailed`] or
/// [`AdapterError::SpawnFailed`].
pub fn check_version(program: &Path, env: &[(OsString, OsString)]) -> Result<(), AdapterError> {
    check_version_within(program, env, VERSION_TIMEOUT)
}

/// [`check_version`] with an explicit timeout.
///
/// # Errors
/// As [`check_version`].
pub fn check_version_within(
    program: &Path,
    env: &[(OsString, OsString)],
    timeout: Duration,
) -> Result<(), AdapterError> {
    let mut cmd = base_command(program, None, env);
    cmd.arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = cmd
        .spawn()
        .map_err(|e| AdapterError::SpawnFailed(format!("{:?}", e.kind())))?;
    let tree = skein_procprio::ProcessTree::attach(child.id()).ok();
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(out) = stdout.as_mut() {
            let _ = out.take(64 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                kill_now(&mut child, tree.as_ref());
                let _ = reader.join();
                return Err(AdapterError::VersionCheckFailed("timed out".to_owned()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => {
                kill_now(&mut child, tree.as_ref());
                let _ = reader.join();
                return Err(AdapterError::VersionCheckFailed(format!("{:?}", e.kind())));
            }
        }
    };
    let bytes = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(AdapterError::VersionCheckFailed(format!("exit {status}")));
    }
    let text = String::from_utf8_lossy(&bytes);
    match parse_version(&text) {
        None => Err(AdapterError::VersionCheckFailed(
            "no version in output".to_owned(),
        )),
        Some(found) if found == PINNED_ADAPTER_VERSION => Ok(()),
        Some(found) => Err(AdapterError::WrongVersion { found }),
    }
}
