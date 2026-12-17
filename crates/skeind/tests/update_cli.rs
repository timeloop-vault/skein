//! `skeind update` as a child process: the failures that need no daemon and
//! no network (#994).

mod common;

use std::process::{Command, Output};

use common::identifier;

fn skeind() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_skeind"));
    c.env_remove("SKEIND_IDENTIFIER")
        .env_remove("SKEIND_DATA_DIR");
    c
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn update_without_a_daemon_names_the_missing_daemon() {
    let data = tempfile::tempdir().unwrap();
    let id = identifier("update-none");
    let o = skeind()
        .args(["update", "--identifier", &id, "--data-dir"])
        .arg(data.path())
        .output()
        .expect("run skeind");
    assert!(!o.status.success());
    assert!(stderr(&o).contains("no daemon found"), "{}", stderr(&o));
}

#[test]
fn update_without_identifier_or_variable_reports_the_flag() {
    let data = tempfile::tempdir().unwrap();
    let o = skeind()
        .args(["update", "--data-dir"])
        .arg(data.path())
        .output()
        .expect("run skeind");
    assert!(!o.status.success());
    assert!(
        stderr(&o).contains("missing --identifier"),
        "{}",
        stderr(&o)
    );
}
