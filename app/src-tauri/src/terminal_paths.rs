//! File paths in terminal output, Cmd/Ctrl-clicked open
//! (`app/src/terminalPathLinks.ts`). The frontend proposes every stretch
//! of a hovered line that might be a path; this side keeps the ones that
//! exist, so only real files are links, and opens one in the OS default
//! app on click.
//!
//! Where each command runs (#991), by the `daemon` the frontend names:
//!
//! - `resolve_terminal_paths`: the local daemon is answered here, on this
//!   machine's disk, and is not scoped to the room: an agent's screenshots
//!   and scratch files live outside the worktree, and those are the paths
//!   worth clicking. A remote daemon is asked (`fs` `ResolvePaths`) and
//!   answers from its own disk under its own path rules; this side never
//!   stats a remote path locally.
//! - `open_terminal_path`: local only. Opening hands the path to the OS, the
//!   same trust the terminal's URL clicks already have, and a path on another
//!   host means nothing to this machine's opener, so a remote or unknown
//!   daemon is refused (`local_only`) before the opener is reached.
//! - `files_path_in_room` is a plain forwarder and lives in `commands/fs.rs`.

use std::path::{Path, PathBuf};

use skein_proto::Request;
use skein_proto::request::FsRequest;
use tauri::{AppHandle, Runtime, State};
use tauri_plugin_opener::OpenerExt;

use crate::commands::link::call_json;
use crate::daemon_conn::DaemonSet;

/// The most the frontend sends (`MAX_PATHS`); a bound, not a contract.
const MAX_CANDIDATES: usize = 64;

/// The refusal for a path on a daemon that is not this machine's.
const LOCAL_ONLY: &str = "local_only: this path is on another host";

/// Where a command runs.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    Local,
    Remote,
}

/// `is_local` is the answer of the daemon set for the `daemon` argument:
/// `Err` is an unknown id, which is an error for a forwarder.
fn route(is_local: Result<bool, String>) -> Result<Route, String> {
    is_local.map(|local| if local { Route::Local } else { Route::Remote })
}

/// Whether `daemon` is this machine's own daemon: none, or the local one by
/// the id it answered with.
fn is_local(set: &DaemonSet, daemon: Option<&str>) -> Result<bool, String> {
    set.resolve(daemon).map(|s| s.require_local().is_ok())
}

/// The opener may only be reached for the local daemon; a remote or unknown
/// one is refused with a bare code.
fn require_local_opener(is_local: Result<bool, String>) -> Result<(), String> {
    match route(is_local) {
        Ok(Route::Local) => Ok(()),
        Ok(Route::Remote) | Err(_) => Err(LOCAL_ONLY.to_owned()),
    }
}

/// For each candidate, the absolute path it names if that exists, else
/// `None`, in order. Relative candidates resolve against `cwd`, `~/…`
/// against the home directory. A remote daemon answers from its own disk.
///
/// Async + `spawn_blocking`: a stat on a slow or network mount must not
/// hold the main thread (#171).
#[tauri::command]
pub async fn resolve_terminal_paths(
    cwd: String,
    candidates: Vec<String>,
    daemon: Option<String>,
    set: State<'_, DaemonSet>,
) -> Result<Vec<Option<String>>, String> {
    match route(is_local(&set, daemon.as_deref()))? {
        Route::Local => {
            tauri::async_runtime::spawn_blocking(move || resolve_local(&cwd, &candidates))
                .await
                .map_err(|e| e.to_string())
        }
        Route::Remote => {
            let link = set.link(daemon.as_deref())?;
            let request = Request::Fs(FsRequest::ResolvePaths { cwd, candidates });
            let reply = call_json(&link, request).await?;
            serde_json::from_value(reply).map_err(|e| format!("bad resolvePaths reply: {e}"))
        }
    }
}

/// The local daemon's answer: this machine's disk and home directory.
fn resolve_local(cwd: &str, candidates: &[String]) -> Vec<Option<String>> {
    let home = crate::home_dir();
    candidates
        .iter()
        .take(MAX_CANDIDATES)
        .map(|c| {
            resolve(Path::new(cwd), home.as_deref(), c)
                .and_then(|p| p.into_os_string().into_string().ok())
        })
        .collect()
}

/// Opens `path` with whatever the OS registers for it, off the main
/// thread: the opener spawns a process (`open`, `xdg-open`) or calls
/// `ShellExecute`. Local daemon only (`local_only` otherwise).
#[tauri::command]
pub async fn open_terminal_path<R: Runtime>(
    app: AppHandle<R>,
    path: String,
    daemon: Option<String>,
    set: State<'_, DaemonSet>,
) -> Result<(), String> {
    require_local_opener(is_local(&set, daemon.as_deref()))?;
    if !Path::new(&path).is_absolute() {
        return Err(format!("not an absolute path: {path}"));
    }
    tracing::info!(path = %path, "open terminal path");
    tauri::async_runtime::spawn_blocking(move || app.opener().open_path(path, None::<&str>))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

fn resolve(cwd: &Path, home: Option<&Path>, candidate: &str) -> Option<PathBuf> {
    let path = match candidate
        .strip_prefix("~/")
        .or_else(|| candidate.strip_prefix("~\\"))
    {
        Some(rest) => home?.join(rest),
        // `join` with an absolute candidate replaces `cwd` outright.
        None => cwd.join(candidate),
    };
    // Not canonicalized: on Windows that yields a `\\?\` path some
    // handlers refuse, and the OS resolves `..` itself.
    (path.is_absolute() && std::fs::metadata(&path).is_ok()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("sub/shot.png"), b"png").unwrap();
        dir
    }

    #[test]
    fn absolute_path_that_exists_resolves_to_itself() {
        let dir = tree();
        let abs = dir.path().join("sub/shot.png");
        let got = resolve(Path::new("/nowhere"), None, abs.to_str().unwrap());
        assert_eq!(got, Some(abs));
    }

    #[test]
    fn relative_path_resolves_against_cwd() {
        let dir = tree();
        let got = resolve(dir.path(), None, "sub/shot.png");
        assert_eq!(got, Some(dir.path().join("sub/shot.png")));
        assert_eq!(
            resolve(dir.path(), None, "./sub/../sub/shot.png"),
            Some(dir.path().join("./sub/../sub/shot.png"))
        );
    }

    #[test]
    fn directories_resolve_too() {
        let dir = tree();
        assert_eq!(
            resolve(dir.path(), None, "sub"),
            Some(dir.path().join("sub"))
        );
    }

    #[test]
    fn missing_paths_do_not_resolve() {
        let dir = tree();
        assert_eq!(resolve(dir.path(), None, "and/or"), None);
        assert_eq!(resolve(dir.path(), None, "sub/missing.png"), None);
    }

    #[test]
    fn tilde_resolves_against_home_and_needs_one() {
        let dir = tree();
        assert_eq!(
            resolve(Path::new("/nowhere"), Some(dir.path()), "~/sub/shot.png"),
            Some(dir.path().join("sub/shot.png"))
        );
        assert_eq!(resolve(Path::new("/nowhere"), None, "~/sub/shot.png"), None);
    }

    #[test]
    fn relative_cwd_never_yields_a_relative_path() {
        // A relative result would open against Skein's own process cwd.
        assert_eq!(resolve(Path::new(""), None, "Cargo.toml"), None);
    }

    #[test]
    fn a_remote_or_unknown_daemon_never_reaches_the_opener() {
        assert_eq!(require_local_opener(Ok(true)), Ok(()));
        assert_eq!(
            require_local_opener(Ok(false)),
            Err("local_only: this path is on another host".to_owned())
        );
        assert!(
            require_local_opener(Err("unknown daemon x".to_owned()))
                .unwrap_err()
                .starts_with("local_only")
        );
    }

    #[test]
    fn route_follows_the_daemon_and_errors_on_an_unknown_one() {
        assert_eq!(route(Ok(true)), Ok(Route::Local));
        assert_eq!(route(Ok(false)), Ok(Route::Remote));
        assert_eq!(
            route(Err("unknown daemon x".to_owned())),
            Err("unknown daemon x".to_owned())
        );
    }

    #[test]
    fn local_resolve_keeps_order_and_the_cap() {
        let dir = tree();
        let cwd = dir.path().to_str().unwrap();
        let mut candidates = vec!["sub/shot.png".to_owned(), "nope".to_owned()];
        candidates.resize(MAX_CANDIDATES + 5, "nope".to_owned());
        let got = resolve_local(cwd, &candidates);
        assert_eq!(got.len(), MAX_CANDIDATES);
        assert!(got[0].is_some());
        assert!(got[1].is_none());
    }
}
