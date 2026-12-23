//! Locating, describing and spawning the two helper executables the app
//! starts detached after the skeind cutover (#800): `skeind` (the daemon)
//! and `skein-tray`. Pure functions over plain values, so none of it needs a
//! Tauri app except [`ProfileInfo::from_app`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use tauri::Manager;

#[cfg(test)]
mod tests;
mod watch;

pub(crate) use watch::ChildWatch;

/// The per-profile executable base names (no directory, no suffix).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SidecarNames {
    pub daemon: String,
    pub tray: String,
}

impl SidecarNames {
    /// Resolves the names from `bundle.externalBin` entries such as
    /// `binaries/skeind-dev`: each entry's final path component, matched as
    /// `skein-tray[-*]` (tray) or `skeind[-*]` (daemon). A bundle that ships
    /// the tray outside `externalBin` (macOS, #917) has no tray entry; with
    /// `derive_missing_tray` its name is then the daemon's suffix on
    /// `skein-tray`.
    ///
    /// # Errors
    /// Either name is missing (the tray only when `derive_missing_tray` is
    /// false); the message says which and what was looked at.
    pub fn resolve<S: AsRef<str>>(
        external_bin: &[S],
        derive_missing_tray: bool,
    ) -> Result<Self, String> {
        let mut daemon = None;
        let mut tray = None;
        for entry in external_bin {
            let entry = entry.as_ref();
            let base = entry.rsplit(['/', '\\']).next().unwrap_or(entry);
            if is_name(base, "skein-tray") {
                tray = Some(base.to_owned());
            } else if is_name(base, "skeind") {
                daemon = Some(base.to_owned());
            }
        }
        let list = || {
            external_bin
                .iter()
                .map(AsRef::as_ref)
                .collect::<Vec<_>>()
                .join(", ")
        };
        let daemon = daemon.ok_or_else(|| {
            format!(
                "no `skeind` or `skeind-*` entry in bundle.externalBin [{}]",
                list()
            )
        })?;
        let tray = match tray {
            Some(tray) => tray,
            None if derive_missing_tray => {
                let suffix = daemon.strip_prefix("skeind").unwrap_or_default();
                format!("skein-tray{suffix}")
            }
            None => {
                return Err(format!(
                    "no `skein-tray` or `skein-tray-*` entry in bundle.externalBin [{}]",
                    list()
                ));
            }
        };
        Ok(Self { daemon, tray })
    }
}

fn is_name(base: &str, stem: &str) -> bool {
    base == stem
        || base
            .strip_prefix(stem)
            .is_some_and(|rest| rest.starts_with('-') && rest.len() > 1)
}

/// The executable `name` beside the app: `<exe_dir>/<name><EXE_SUFFIX>`.
///
/// # Errors
/// The file does not exist, or is the zero-byte placeholder `build.rs`
/// writes for a helper that was not built.
pub(crate) fn resolve_path(exe_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let path = exe_dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() == 0 => Err(format!(
            "helper executable {} is a build placeholder; run `node scripts/build-sidecars.mjs <dev|local|release>` in app/ (tauri dev and tauri build do this)",
            path.display()
        )),
        Ok(meta) if meta.is_file() => Ok(path),
        _ => Err(format!("helper executable not found: {}", path.display())),
    }
}

/// `<Contents>/Helpers/<name>` when `exe_dir` is a macOS bundle's
/// `Contents/MacOS` and that file exists and is not empty. The tray lives
/// there because an executable under `Contents/MacOS` that creates an
/// `NSApplication` is registered by `LaunchServices` as the app itself, which
/// breaks reopening the app after Cmd+Q (#917).
fn bundle_helper_path(exe_dir: &Path, name: &str) -> Option<PathBuf> {
    if exe_dir.file_name()? != "MacOS" {
        return None;
    }
    let contents = exe_dir.parent()?;
    if contents.file_name()? != "Contents" {
        return None;
    }
    let path = contents.join("Helpers").join(name);
    std::fs::metadata(&path)
        .is_ok_and(|meta| meta.is_file() && meta.len() > 0)
        .then_some(path)
}

/// [`resolve_path`], preferring the bundle's `Contents/Helpers/<name>` when
/// `prefer_bundle_helpers` (macOS builds) and it is there. The error names
/// the beside-the-exe path, the fallback.
///
/// # Errors
/// As [`resolve_path`].
pub(crate) fn resolve_helper_path(
    exe_dir: &Path,
    name: &str,
    prefer_bundle_helpers: bool,
) -> Result<PathBuf, String> {
    if prefer_bundle_helpers && let Some(path) = bundle_helper_path(exe_dir, name) {
        return Ok(path);
    }
    resolve_path(exe_dir, name)
}

/// The directory of the running app executable, where the helpers sit.
///
/// # Errors
/// The current executable path cannot be read or has no parent.
pub(crate) fn app_exe_dir() -> Result<PathBuf, String> {
    let exe =
        std::env::current_exe().map_err(|e| format!("cannot find the app executable: {e}"))?;
    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("app executable has no parent dir: {}", exe.display()))
}

/// What both argument builders need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProfileInfo {
    pub identifier: String,
    /// Must be the very value given to `Endpoint::for_profile(identifier,
    /// data_dir)`: the Windows pipe name hashes the string as spelled, so the
    /// app, the daemon and the tray all have to see the same spelling.
    pub data_dir: PathBuf,
    pub resource_dir: PathBuf,
    pub log_dir: PathBuf,
    /// The build's first deep-link scheme. `None` when the build has none:
    /// skeind then hands out no room links, and the tray cannot be started
    /// (it requires `--scheme`).
    pub scheme: Option<String>,
    pub label: String,
}

impl ProfileInfo {
    /// # Errors
    /// The data, resource or log dir cannot be resolved.
    pub fn from_app(app: &tauri::AppHandle) -> Result<Self, String> {
        let config = app.config();
        let path = app.path();
        Ok(Self {
            identifier: config.identifier.clone(),
            data_dir: path
                .app_data_dir()
                .map_err(|e| format!("cannot resolve the app data dir: {e}"))?,
            resource_dir: path
                .resource_dir()
                .map_err(|e| format!("cannot resolve the resource dir (skeind needs it): {e}"))?,
            log_dir: path
                .app_log_dir()
                .map_err(|e| format!("cannot resolve the log dir: {e}"))?,
            scheme: crate::open_request::configured_schemes(config)
                .into_iter()
                .next(),
            label: config
                .product_name
                .clone()
                .unwrap_or_else(|| "Skein".to_owned()),
        })
    }

    /// `skeind --identifier <id> --data-dir <p> --resource-dir <p> --log-dir <p>`,
    /// and `--link-scheme <s>` when the build has a scheme (#1093). A flag is
    /// safe: the app starts the skeind shipped beside it.
    pub fn daemon_args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "--identifier".into(),
            self.identifier.clone().into(),
            "--data-dir".into(),
            self.data_dir.clone().into(),
            "--resource-dir".into(),
            self.resource_dir.clone().into(),
            "--log-dir".into(),
            self.log_dir.clone().into(),
        ];
        if let Some(scheme) = &self.scheme {
            args.extend(["--link-scheme".into(), scheme.clone().into()]);
        }
        args
    }

    /// `skein-tray --identifier <id> --data-dir <p> --log-dir <p> --scheme <s>
    /// --label <l> --app-exe <p>`; `None` when the build has no scheme.
    /// `app_exe` is the executable of the app starting the tray: "Open Skein"
    /// launches exactly that one, never whatever the OS has registered (#918).
    pub fn tray_args(&self, app_exe: &Path) -> Option<Vec<OsString>> {
        let scheme = self.scheme.as_ref()?;
        Some(vec![
            "--identifier".into(),
            self.identifier.clone().into(),
            "--data-dir".into(),
            self.data_dir.clone().into(),
            "--log-dir".into(),
            self.log_dir.clone().into(),
            "--scheme".into(),
            scheme.clone().into(),
            "--label".into(),
            self.label.clone().into(),
            "--app-exe".into(),
            app_exe.into(),
        ])
    }
}

/// The executable the tray's "Open Skein" starts (#924). `appimage` is
/// `$APPIMAGE`: an `AppImage`'s `current_exe` is inside a mount that vanishes
/// when it quits, so the image file itself is used. An empty or relative value
/// is ignored, because the tray rejects a relative `--app-exe`. The caller
/// passes it only on Linux.
pub(crate) fn tray_app_exe(current_exe: PathBuf, appimage: Option<OsString>) -> PathBuf {
    appimage
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or(current_exe)
}

/// Starts `program` detached, so it outlives the app, and returns its pid.
/// Stdio is null (the tray's case; skeind goes through [`spawn_watched`]) and
/// the environment is inherited untouched.
///
/// # Errors
/// The spawn failed (on Windows, after the no-breakaway retry).
pub(crate) fn spawn_detached(program: &Path, args: &[OsString]) -> std::io::Result<u32> {
    let child = spawn_platform(program, args, false)?;
    let pid = child.id();
    reap(child);
    Ok(pid)
}

/// [`spawn_detached`] for skeind (#895): stderr is piped and drained, and a
/// waiter records the exit, both readable through the returned watch.
///
/// # Errors
/// The spawn failed (on Windows, after the no-breakaway retry).
pub(crate) fn spawn_watched(
    program: &Path,
    args: &[OsString],
) -> std::io::Result<(u32, ChildWatch)> {
    let child = spawn_platform(program, args, true)?;
    let pid = child.id();
    Ok((pid, watch::watch(child)))
}

fn command(program: &Path, args: &[OsString], pipe_stderr: bool) -> Command {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(if pipe_stderr {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    cmd
}

#[cfg(windows)]
fn spawn_platform(
    program: &Path,
    args: &[OsString],
    pipe_stderr: bool,
) -> std::io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;

    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    const ERROR_ACCESS_DENIED: i32 = 5;

    let base = CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP;
    match command(program, args, pipe_stderr)
        .creation_flags(base | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
    {
        // The parent's job forbids breakaway: run without it.
        Err(e)
            if e.kind() == std::io::ErrorKind::PermissionDenied
                || e.raw_os_error() == Some(ERROR_ACCESS_DENIED) =>
        {
            command(program, args, pipe_stderr)
                .creation_flags(base)
                .spawn()
        }
        other => other,
    }
}

#[cfg(unix)]
fn spawn_platform(
    program: &Path,
    args: &[OsString],
    pipe_stderr: bool,
) -> std::io::Result<std::process::Child> {
    // No `process_group(0)` here (#894): a group leader cannot `setsid`, and
    // the helper (skeind, skein-tray) detaches itself with `setsid` on start,
    // which gives it its own session and group, out of reach of a terminal's
    // Ctrl+C, SIGHUP and the app's group signals.
    command(program, args, pipe_stderr).spawn()
}

/// Unix: a child that exits while the app still runs stays a zombie until
/// waited on. A parked thread per helper (two at most, for the app's life)
/// waits, so none lingers. Windows has no zombies; dropping the handle
/// suffices.
#[cfg(unix)]
fn reap(mut child: std::process::Child) {
    let _ = std::thread::Builder::new()
        .name("skein-helper-reaper".to_owned())
        .spawn(move || {
            let _ = child.wait();
        });
}

#[cfg(not(unix))]
fn reap(child: std::process::Child) {
    drop(child);
}
