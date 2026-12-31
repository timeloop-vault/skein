use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use super::adapter::{
    ADAPTER_COMMAND, AdapterError, INSTALL_HINT, PINNED_ADAPTER_VERSION, check_version,
    check_version_within, locate, parse_version,
};
use super::process::{AdapterProcess, CLAUDE_EXECUTABLE_VAR, PROTOCOL_VAR, layered_env};
use crate::spawn_env::lookups::spawn_settings_store;
use crate::spawn_env::state::SpawnEnvState;
use crate::spawn_settings::{self, ChildPriority, SpawnSettings};

const WAIT: Duration = Duration::from_secs(10);

fn full_env() -> Vec<(OsString, OsString)> {
    std::env::vars_os().collect()
}

/// A version-printing stand-in adapter: a `.cmd` on Windows (the npm shim
/// shape), a `#!/bin/sh` script elsewhere.
fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    #[cfg(windows)]
    {
        let path = dir.join(format!("{name}.cmd"));
        std::fs::write(&path, format!("@echo off\r\n{body}\r\n")).unwrap();
        path
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
}

/// A shell that reads commands from stdin and exits at EOF.
fn shell() -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(std::env::var_os("ComSpec").unwrap())
    }
    #[cfg(unix)]
    {
        PathBuf::from("/bin/sh")
    }
}

fn spawn_shell(
    priority: ChildPriority,
) -> (
    AdapterProcess,
    Arc<AtomicUsize>,
    mpsc::Receiver<Option<i32>>,
) {
    let calls = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel();
    let counter = Arc::clone(&calls);
    let dir = std::env::temp_dir();
    let process = AdapterProcess::spawn(
        &shell(),
        &dir,
        &full_env(),
        Path::new("claude"),
        priority,
        Box::new(move |code| {
            counter.fetch_add(1, Ordering::SeqCst);
            let _ = tx.send(code);
        }),
    )
    .expect("spawn");
    (process, calls, rx)
}

#[test]
fn version_parsing_table() {
    let cases: [(&str, Option<&str>); 9] = [
        ("0.117.0", Some("0.117.0")),
        ("0.117.0\n", Some("0.117.0")),
        ("0.117.0\r\n", Some("0.117.0")),
        ("claude-agent-acp v0.117.0\n", Some("0.117.0")),
        ("claude-agent-acp 0.117.0 (node 22.1.0)", Some("0.117.0")),
        ("0.117.0-beta.1", Some("0.117.0-beta.1")),
        ("1.2", None),
        ("garbage", None),
        ("", None),
    ];
    for (input, want) in cases {
        assert_eq!(parse_version(input).as_deref(), want, "{input:?}");
    }
}

#[test]
fn error_messages_name_the_pin_and_the_install_command() {
    let all = [
        AdapterError::NotFound,
        AdapterError::WrongVersion {
            found: "0.1.0".into(),
        },
        AdapterError::VersionCheckFailed(r"C:\secret\dir".into()),
        AdapterError::SpawnFailed("/home/someone/bin".into()),
    ];
    for e in all {
        let msg = e.user_message();
        assert!(msg.contains(PINNED_ADAPTER_VERSION), "{msg}");
        assert!(msg.contains(INSTALL_HINT), "{msg}");
        assert!(!msg.contains("secret") && !msg.contains("someone"), "{msg}");
    }
    let wrong = AdapterError::WrongVersion {
        found: "0.1.0".into(),
    };
    assert!(wrong.user_message().contains("0.1.0"));
}

/// A relative `structuredAdapterPath` is executed against whatever directory
/// the daemon or harness happens to be in, so it is refused even when the file
/// exists. Cargo runs tests with the package directory as the working
/// directory, so `Cargo.toml` is a relative path that really resolves to a
/// file (checked below); the process directory is not changed.
#[test]
fn locate_refuses_a_relative_override_even_when_the_file_exists() {
    let relative = "Cargo.toml";
    assert!(
        Path::new(relative).is_file(),
        "the premise: this relative path resolves from the test's cwd"
    );
    let dir = tempfile::tempdir().unwrap();
    write_script(dir.path(), ADAPTER_COMMAND, "echo 0.117.0");
    let path: OsString = dir.path().into();
    // Not a fall back to PATH either, though PATH has the adapter.
    assert_eq!(locate(Some(relative), &path), Err(AdapterError::NotFound));
    assert_eq!(
        locate(Some(&format!("./{relative}")), &path),
        Err(AdapterError::NotFound)
    );

    // The same file, absolute, is accepted; an absolute missing one is not.
    let absolute = Path::new(env!("CARGO_MANIFEST_DIR")).join(relative);
    let given = absolute.to_string_lossy().into_owned();
    assert_eq!(locate(Some(&given), &path).unwrap(), absolute);
    let missing = dir.path().join("missing").to_string_lossy().into_owned();
    assert_eq!(locate(Some(&missing), &path), Err(AdapterError::NotFound));
}

#[test]
fn locate_uses_the_override_then_path() {
    let dir = tempfile::tempdir().unwrap();
    let script = write_script(dir.path(), ADAPTER_COMMAND, "echo 0.117.0");
    let path: OsString = dir.path().into();
    let found = locate(None, &path).unwrap();
    assert_eq!(
        found.file_stem().unwrap().to_string_lossy(),
        ADAPTER_COMMAND
    );
    let custom = script.to_string_lossy().into_owned();
    assert_eq!(locate(Some(&custom), OsStr::new("")).unwrap(), script);
    // A configured path that is gone does not fall back to PATH.
    let gone = dir.path().join("nope").to_string_lossy().into_owned();
    assert_eq!(locate(Some(&gone), &path), Err(AdapterError::NotFound));
    // Blank override means "not set".
    assert!(locate(Some("  "), &path).is_ok());
    assert_eq!(locate(None, OsStr::new("")), Err(AdapterError::NotFound));
}

#[test]
fn check_version_accepts_only_the_pin() {
    let dir = tempfile::tempdir().unwrap();
    let env = full_env();
    let ok = write_script(dir.path(), "ok", &format!("echo {PINNED_ADAPTER_VERSION}"));
    assert_eq!(check_version(&ok, &env), Ok(()));
    let old = write_script(dir.path(), "old", "echo 0.116.0");
    assert_eq!(
        check_version(&old, &env),
        Err(AdapterError::WrongVersion {
            found: "0.116.0".into()
        })
    );
    let junk = write_script(dir.path(), "junk", "echo hello");
    assert!(matches!(
        check_version(&junk, &env),
        Err(AdapterError::VersionCheckFailed(_))
    ));
    let missing = dir.path().join("missing-program");
    assert!(matches!(
        check_version(&missing, &env),
        Err(AdapterError::SpawnFailed(_))
    ));
}

#[test]
fn check_version_times_out_and_kills() {
    let dir = tempfile::tempdir().unwrap();
    #[cfg(windows)]
    let body = "ping -n 30 127.0.0.1 >nul";
    #[cfg(unix)]
    let body = "sleep 30";
    let slow = write_script(dir.path(), "slow", body);
    let started = std::time::Instant::now();
    let result = check_version_within(&slow, &full_env(), Duration::from_millis(300));
    assert_eq!(
        result,
        Err(AdapterError::VersionCheckFailed("timed out".into()))
    );
    assert!(started.elapsed() < Duration::from_secs(8));
}

#[test]
fn the_adapter_variables_win_over_inherited_values() {
    let env = vec![
        (OsString::from("PATH"), OsString::from("/bin")),
        (
            OsString::from(CLAUDE_EXECUTABLE_VAR),
            OsString::from("stale"),
        ),
        (OsString::from(PROTOCOL_VAR), OsString::from("v0")),
    ];
    let out = layered_env(&env, Path::new("/x/claude"));
    let get = |k: &str| {
        let all: Vec<_> = out.iter().filter(|(n, _)| n == k).collect();
        assert_eq!(all.len(), 1, "{k} appears once");
        all[0].1.clone()
    };
    assert_eq!(get(CLAUDE_EXECUTABLE_VAR), OsString::from("/x/claude"));
    assert_eq!(get(PROTOCOL_VAR), OsString::from("v1"));
    assert_eq!(get("PATH"), OsString::from("/bin"));
}

#[test]
fn closing_stdin_ends_the_child_and_on_exit_runs_once() {
    let (mut process, calls, rx) = spawn_shell(ChildPriority::Lowered);
    assert!(process.pid() > 0);
    assert!(process.close_stdin_and_wait(WAIT));
    assert!(rx.recv_timeout(WAIT).is_ok());
    // Kill after exit is a no-op, and so is a second one.
    process.kill();
    process.kill();
    drop(process);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

/// A Claude Code child that outlives its adapter is ended when the waiter
/// reaps the adapter (#959): the stand-in backgrounds a `sleep` in the
/// adapter's group, then exits when its stdin closes.
#[cfg(unix)]
#[test]
fn a_child_that_outlives_the_adapter_is_ended_at_the_reap() {
    use std::io::{Read, Write};
    let (mut process, calls, rx) = spawn_shell(ChildPriority::Normal);
    let (mut stdout, mut stdin) = process.take_stdio().expect("stdio");
    stdin
        .write_all(b"sleep 60 &\necho started\n")
        .expect("script");
    let (tx, eof) = mpsc::channel();
    std::thread::spawn(move || {
        let mut seen = Vec::new();
        let mut buf = [0_u8; 64];
        loop {
            match stdout.read(&mut buf) {
                Ok(0) | Err(_) => {
                    let _ = tx.send(None);
                    return;
                }
                Ok(n) => {
                    seen.extend_from_slice(&buf[..n]);
                    if seen.windows(7).any(|w| w == b"started") {
                        let _ = tx.send(Some(()));
                    }
                }
            }
        }
    });
    assert_eq!(eof.recv_timeout(WAIT).expect("started"), Some(()));
    drop(stdin);
    assert!(process.close_stdin_and_wait(WAIT));
    assert!(rx.recv_timeout(WAIT).is_ok());
    // The survivor holds the stdout write end: EOF means it is gone.
    let margin = skein_procprio::tree::UNIX_KILL_GRACE + Duration::from_secs(5);
    while eof
        .recv_timeout(margin)
        .expect("survivor still running")
        .is_some()
    {}
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn kill_ends_the_child_and_is_idempotent() {
    let (mut process, calls, rx) = spawn_shell(ChildPriority::Normal);
    assert!(process.take_stdio().is_some());
    assert!(process.take_stdio().is_none());
    // The pipes were handed out and stay open: only kill can end it.
    process.kill();
    assert!(rx.recv_timeout(WAIT).is_ok());
    process.kill();
    assert!(process.close_stdin_and_wait(WAIT));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn dropping_the_process_ends_the_child() {
    let (process, _calls, rx) = spawn_shell(ChildPriority::Normal);
    drop(process);
    assert!(rx.recv_timeout(WAIT).is_ok());
}

#[test]
fn spawn_failure_is_reported() {
    let err = AdapterProcess::spawn(
        Path::new("definitely-not-a-program-937"),
        &std::env::temp_dir(),
        &full_env(),
        Path::new("claude"),
        ChildPriority::Normal,
        Box::new(|_| {}),
    )
    .err()
    .expect("must fail");
    assert!(matches!(err, AdapterError::SpawnFailed(_)));
}

#[test]
fn settings_field_serde() {
    let json = serde_json::to_string(&SpawnSettings::default()).unwrap();
    assert!(!json.contains("structuredAdapterPath"));
    let old: SpawnSettings = serde_json::from_str(r#"{"schema":1}"#).unwrap();
    assert_eq!(old.structured_adapter_path, None);
    let set: SpawnSettings =
        serde_json::from_str(r#"{"schema":1,"structuredAdapterPath":"/opt/acp"}"#).unwrap();
    assert_eq!(set.structured_adapter_path.as_deref(), Some("/opt/acp"));
    assert!(
        serde_json::to_string(&set)
            .unwrap()
            .contains(r#""structuredAdapterPath":"/opt/acp""#)
    );
}

#[test]
fn a_whole_settings_save_cannot_erase_or_change_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let st = SpawnEnvState {
        data_dir: dir.path().to_path_buf(),
        settings: parking_lot::RwLock::new(SpawnSettings {
            structured_adapter_path: Some("/opt/acp".into()),
            ..SpawnSettings::default()
        }),
        degraded: parking_lot::RwLock::new(None),
    };
    // What the current UI sends back: no such field.
    let saved = spawn_settings_store(
        &st,
        SpawnSettings::default(),
        crate::spawn_settings::SentKeys::of(&serde_json::Value::Null),
    )
    .unwrap();
    assert_eq!(saved.structured_adapter_path.as_deref(), Some("/opt/acp"));
    assert_eq!(
        st.snapshot().structured_adapter_path.as_deref(),
        Some("/opt/acp")
    );
    let on_disk = spawn_settings::load(dir.path()).0;
    assert_eq!(on_disk.structured_adapter_path.as_deref(), Some("/opt/acp"));
}
