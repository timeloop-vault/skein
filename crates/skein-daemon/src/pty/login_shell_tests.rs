use std::cell::Cell;

use super::login_shell::{account_login_shell, resolve_probe_shell};

fn hard_fallback() -> &'static str {
    if cfg!(target_os = "macos") {
        "/bin/zsh"
    } else {
        "/bin/bash"
    }
}

fn account(shell: &str) -> impl FnOnce() -> Option<String> + use<'_> {
    move || Some(shell.to_owned())
}

#[test]
fn unset_shell_env_uses_the_account_shell() {
    assert_eq!(
        resolve_probe_shell(None, None, account("/usr/bin/fish")),
        "/usr/bin/fish"
    );
}

#[test]
fn empty_shell_env_uses_the_account_shell() {
    assert_eq!(
        resolve_probe_shell(None, Some(String::new()), account("/usr/bin/fish")),
        "/usr/bin/fish"
    );
}

#[test]
fn configured_shell_beats_env_and_account() {
    let called = Cell::new(false);
    let got = resolve_probe_shell(Some("/opt/sh"), Some("/bin/zsh".into()), || {
        called.set(true);
        Some("/usr/bin/fish".into())
    });
    assert_eq!(got, "/opt/sh");
    assert!(!called.get());
}

#[test]
fn nonempty_shell_env_beats_account_and_skips_the_lookup() {
    let called = Cell::new(false);
    let got = resolve_probe_shell(None, Some("/bin/zsh".into()), || {
        called.set(true);
        Some("/usr/bin/fish".into())
    });
    assert_eq!(got, "/bin/zsh");
    assert!(!called.get());
}

#[test]
fn unusable_account_shell_falls_back_to_the_hard_coded_one() {
    for entry in [
        None,
        Some(String::new()),
        Some("/usr/sbin/nologin".to_owned()),
        Some("/bin/false".to_owned()),
    ] {
        assert_eq!(
            resolve_probe_shell(None, None, || entry.clone()),
            hard_fallback(),
            "account entry {entry:?}"
        );
    }
}

#[test]
fn account_login_shell_reads_this_users_passwd_entry() {
    // A container running as an arbitrary uid has no passwd row; there is
    // nothing to read then, and `None` is the right answer.
    if let Some(shell) = account_login_shell() {
        assert!(shell.starts_with('/'), "not absolute: {shell}");
    }
}
