//! Which shell the `PATH` probe asks (#984). Unix only.

use std::path::Path;

/// The hard-coded last resort: zsh on macOS (the OS default since
/// Catalina), bash elsewhere.
fn fallback_shell() -> String {
    if cfg!(target_os = "macos") {
        "/bin/zsh".into()
    } else {
        "/bin/bash".into()
    }
}

/// Order: configured shell, a non-empty `$SHELL`, the account database's
/// login shell, the hard-coded fallback. The account lookup runs only when
/// the first two gave nothing, and a shell that cannot run a command
/// (`nologin`, `false`) or an empty entry is ignored.
pub(super) fn resolve_probe_shell(
    configured: Option<&str>,
    env_shell: Option<String>,
    account_shell: impl FnOnce() -> Option<String>,
) -> String {
    if let Some(configured) = configured {
        return configured.to_owned();
    }
    if let Some(shell) = env_shell.filter(|s| !s.is_empty()) {
        return shell;
    }
    account_shell()
        .filter(|s| usable_account_shell(s))
        .unwrap_or_else(fallback_shell)
}

fn usable_account_shell(shell: &str) -> bool {
    let name = Path::new(shell).file_name().and_then(|n| n.to_str());
    !shell.is_empty() && !matches!(name, None | Some("nologin" | "false"))
}

/// The current user's login shell from the account database (passwd).
/// Any error, a missing entry or a non-UTF-8 path is `None`.
pub(super) fn account_login_shell() -> Option<String> {
    let user = nix::unistd::User::from_uid(nix::unistd::getuid())
        .ok()
        .flatten()?;
    user.shell.into_os_string().into_string().ok()
}
