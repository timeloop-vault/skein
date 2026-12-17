//! The host commands `skeind pair` and `skeind devices` (#977), run as child
//! processes against a real skeind on a throwaway data dir. Listing a
//! non-empty table end to end needs a device redeemed over the network, which
//! has no request in this slice, so the table is covered by the render unit
//! tests only.

mod common;

use std::path::Path;
use std::process::{Command, Output};

use common::{Daemon, connect_when_ready, identifier, stop_cleanly};
use skein_proto::devices::{ParsedPairing, parse_pairing_string};
use skein_proto::wire::Endpoint;

/// The `skeind` binary with the two host variables removed, so a developer's
/// environment cannot leak in.
fn skeind() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_skeind"));
    c.env_remove("SKEIND_IDENTIFIER")
        .env_remove("SKEIND_DATA_DIR");
    c
}

fn with_flags(args: &[&str], id: &str, data: &Path) -> Output {
    skeind()
        .args(args)
        .arg("--identifier")
        .arg(id)
        .arg("--data-dir")
        .arg(data)
        .output()
        .expect("run skeind")
}

fn with_env(args: &[&str], id: &str, data: &Path) -> Output {
    skeind()
        .args(args)
        .env("SKEIND_IDENTIFIER", id)
        .env("SKEIND_DATA_DIR", data)
        .output()
        .expect("run skeind")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// The one pairing line on stdout, parsed. Asserts on booleans only: the
/// string is a secret and never goes into a message.
fn pairing_of(o: &Output) -> ParsedPairing {
    let out = stdout(o);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 1, "stdout has {} lines", lines.len());
    let parsed = parse_pairing_string(lines[0]);
    assert!(parsed.is_some(), "stdout is not a pairing string");
    parsed.unwrap()
}

#[tokio::test]
async fn pair_devices_and_revoke_against_a_running_daemon() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("devices_cli");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start_with(&id, data.path(), &["--listen", "127.0.0.1:0"]);
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    // Pair through the flags.
    let first = with_flags(
        &["pair", "--name", "phone", "--expires", "30d"],
        &id,
        data.path(),
    );
    assert!(
        first.status.success(),
        "exit {:?}: {}",
        first.status,
        stderr(&first)
    );
    let p1 = pairing_of(&first);
    let err = stderr(&first);
    assert!(!err.contains(&p1.code), "stderr carries the secret code");
    assert!(
        !err.contains("skeinpair1"),
        "stderr carries the pairing string"
    );
    assert!(err.contains(&p1.key_hash), "stderr names the key hash");
    assert!(err.contains("5 minutes"), "{err}");
    let tls = data.path().join("tls");
    assert!(tls.join("skeind-key.pem").is_file());
    assert!(tls.join("skeind-cert.pem").is_file());

    // Pair again, finding the daemon only through the environment.
    let second = with_env(&["pair"], &id, data.path());
    assert!(second.status.success(), "{}", stderr(&second));
    let p2 = pairing_of(&second);
    assert_eq!(p2.key_hash, p1.key_hash, "the same certificate");
    assert_ne!(p2.code, p1.code, "a new code");

    // Nothing was redeemed, so nobody is paired.
    let list = with_flags(&["devices"], &id, data.path());
    assert!(list.status.success(), "{}", stderr(&list));
    assert_eq!(stdout(&list).trim_end(), "no paired devices");
    let list = with_env(&["devices"], &id, data.path());
    assert_eq!(stdout(&list).trim_end(), "no paired devices");

    // Revoking one that does not exist.
    let revoke = with_flags(&["devices", "revoke", "nope"], &id, data.path());
    assert_eq!(revoke.status.code(), Some(1));
    assert_eq!(stdout(&revoke), "");
    let err = stderr(&revoke);
    assert!(err.starts_with("skeind: no such device"), "{err}");

    // Input the daemon refuses: a name over 64 characters.
    let long = "x".repeat(65);
    let bad = with_flags(&["pair", "--name", &long], &id, data.path());
    assert_eq!(bad.status.code(), Some(1));
    assert!(stdout(&bad).is_empty(), "no pairing string for a refusal");
    assert!(
        stderr(&bad).contains("the device name is not valid"),
        "{}",
        stderr(&bad)
    );

    // A refused pairing did not void the earlier one's certificate.
    let third = with_flags(&["pair", "--name", "tablet"], &id, data.path());
    assert!(third.status.success(), "{}", stderr(&third));
    assert_eq!(pairing_of(&third).key_hash, p1.key_hash);

    stop_cleanly(&client, &mut daemon).await;
}

/// The null device as stdout: the check must refuse before a pairing opens.
/// The test file has no way to ask the daemon whether a pairing is open, so
/// this asserts the exit code and the message only.
#[cfg(unix)]
#[tokio::test]
async fn pair_refuses_a_discarding_stdout() {
    use std::process::Stdio;

    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("devices_cli_null");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    let out = skeind()
        .arg("pair")
        .arg("--identifier")
        .arg(&id)
        .arg("--data-dir")
        .arg(data.path())
        .stdout(Stdio::null())
        .output()
        .expect("run skeind");
    // `output()` pipes stdout only when it was left unset, so the null device
    // configured above is what the child saw.
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(out.stdout, b"");
    let err = stderr(&out);
    assert!(err.contains("stdout is closed or discards output"), "{err}");
    assert!(
        !err.contains("skeinpair1"),
        "stderr carries a pairing string"
    );

    stop_cleanly(&client, &mut daemon).await;
}

#[tokio::test]
async fn pair_against_a_daemon_without_listen_says_so() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("devices_cli_nolisten");
    let endpoint = Endpoint::for_profile(&id, data.path());
    let mut daemon = Daemon::start(&id, data.path());
    let client = connect_when_ready(&endpoint, &mut daemon).await;

    let out = with_flags(&["pair"], &id, data.path());
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "");
    assert!(
        stderr(&out).contains("--listen <addr:port>"),
        "{}",
        stderr(&out)
    );
    assert!(!data.path().join("tls").exists());

    stop_cleanly(&client, &mut daemon).await;
}

#[test]
fn pair_without_a_daemon_says_so() {
    let data = tempfile::TempDir::new().unwrap();
    let id = identifier("devices_cli_none");
    let out = with_flags(&["pair"], &id, data.path());
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stdout(&out), "");
    let err = stderr(&out);
    assert!(err.contains("no daemon found"), "{err}");
    assert!(err.contains(&id), "{err}");
    let out = with_flags(&["devices"], &id, data.path());
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("no daemon found"));
}

#[test]
fn pair_without_an_identifier_is_a_usage_error() {
    let data = tempfile::TempDir::new().unwrap();
    let out = skeind()
        .arg("pair")
        .arg("--data-dir")
        .arg(data.path())
        .output()
        .expect("run skeind");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(stdout(&out), "");
    let err = stderr(&out);
    assert!(
        err.contains("--identifier") && err.contains("SKEIND_IDENTIFIER"),
        "{err}"
    );

    let out = skeind().arg("pair").output().expect("run skeind");
    assert_eq!(out.status.code(), Some(2));
    let out = skeind()
        .args(["pair", "--expires", "soon"])
        .output()
        .expect("run skeind");
    assert_eq!(out.status.code(), Some(2));
}
