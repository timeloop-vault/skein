use std::path::{Path, PathBuf};

use super::{resolve_shim, shim_target};
use crate::structured::adapter::parse_version;

const LOCAL: &str = "@ECHO off\nGOTO start\n:find_dp0\nSET dp0=%~dp0\nEXIT /b\n:start\nSETLOCAL\nCALL :find_dp0\n\n\"%dp0%\\..\\@anthropic-ai\\claude-code\\bin\\claude.exe\"   %*\n";

const GLOBAL: &str = "@ECHO off\nSETLOCAL\nCALL :find_dp0\n\"%dp0%\\node_modules\\@anthropic-ai\\claude-code\\bin\\claude.exe\"   %*\n";

const JS_TARGET: &str = "@ECHO off\nSETLOCAL\nCALL :find_dp0\nIF EXIST \"%dp0%\\node.exe\" (\n  SET \"_prog=%dp0%\\node.exe\"\n) ELSE (\n  SET \"_prog=node\"\n)\n\"%_prog%\"  \"%dp0%\\node_modules\\pkg\\cli.js\" %*\n";

fn dir() -> PathBuf {
    Path::new("base").join("bin")
}

#[test]
fn local_install_shim_resolves_and_folds_dots() {
    let want = Path::new("base")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin")
        .join("claude.exe");
    assert_eq!(shim_target(LOCAL, &dir()), Some(want));
}

#[test]
fn global_install_shim_resolves() {
    let want = dir()
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin")
        .join("claude.exe");
    assert_eq!(shim_target(GLOBAL, &dir()), Some(want));
}

#[test]
fn crlf_and_tilde_variable_and_forward_slashes() {
    let text = LOCAL.replace('\n', "\r\n");
    assert!(shim_target(&text, &dir()).is_some());
    let text = "\"%~DP0/node_modules/x/CLAUDE.EXE\" %*\r\n";
    let want = dir().join("node_modules").join("x").join("CLAUDE.EXE");
    assert_eq!(shim_target(text, &dir()), Some(want));
}

#[test]
fn js_target_shim_does_not_resolve() {
    assert_eq!(shim_target(JS_TARGET, &dir()), None);
}

#[test]
fn wrapper_with_a_flag_before_the_args_does_not_resolve() {
    let text = "@echo off\n\"%~dp0real\\claude.exe\" --flag %*\n";
    assert_eq!(shim_target(text, &dir()), None);
}

#[test]
fn earlier_lines_do_not_matter_when_the_last_line_is_valid() {
    let text = "@echo off\nset FOO=1\n\n\"%dp0%\\x\\claude.exe\" %*\n\n";
    assert_eq!(
        shim_target(text, &dir()),
        Some(dir().join("x").join("claude.exe"))
    );
}

#[test]
fn trailing_rem_line_does_not_resolve() {
    let text = "\"%dp0%\\x\\claude.exe\" %*\nREM \"%dp0%\\old.exe\" %*\n";
    assert_eq!(shim_target(text, &dir()), None);
}

#[test]
fn drive_segment_in_the_target_does_not_resolve() {
    let text = "\"%dp0%\\C:\\x\\claude.exe\" %*\n";
    assert_eq!(shim_target(text, &dir()), None);
}

#[test]
fn last_line_not_ending_in_the_args_does_not_resolve() {
    assert_eq!(shim_target("\"%dp0%\\x\\claude.exe\"\n", &dir()), None);
    assert_eq!(
        shim_target("\"%dp0%\\x\\claude.exe\" %* >nul\n", &dir()),
        None
    );
}

#[test]
fn text_without_dp0_does_not_resolve() {
    assert_eq!(
        shim_target("@echo off\n\"C:\\x\\claude.exe\" %*\n", &dir()),
        None
    );
}

#[test]
fn resolve_shim_reads_the_file_and_checks_the_target() {
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let shim = bin.join("claude.cmd");
    std::fs::write(&shim, LOCAL).unwrap();

    // Target missing.
    assert_eq!(resolve_shim(&shim), None);

    let target_dir = tmp
        .path()
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin");
    std::fs::create_dir_all(&target_dir).unwrap();
    let target = target_dir.join("claude.exe");
    std::fs::write(&target, b"x").unwrap();
    assert_eq!(resolve_shim(&shim), Some(target));

    // Not a shim by extension.
    let exe = bin.join("claude.exe");
    std::fs::write(&exe, LOCAL).unwrap();
    assert_eq!(resolve_shim(&exe), None);
}

/// Live check against a real npm shim. Run with `SKEIN_LIVE_CLAUDE_SHIM=<abs
/// path of claude.cmd>` and `--ignored`.
#[test]
#[ignore = "needs SKEIN_LIVE_CLAUDE_SHIM, a real npm claude.cmd"]
fn live_shim_resolves_to_a_working_exe() {
    let shim = std::env::var("SKEIN_LIVE_CLAUDE_SHIM").expect("SKEIN_LIVE_CLAUDE_SHIM");
    let target = resolve_shim(Path::new(&shim)).expect("shim resolves");
    assert!(target.is_file());
    assert!(
        target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    );
    let out = std::process::Command::new(&target)
        .arg("--version")
        .output()
        .expect("run");
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let version = parse_version(&text).expect("version");
    println!(
        "resolved {:?} version {version}",
        target.file_name().unwrap()
    );
}
