use std::ffi::OsString;
use std::path::PathBuf;

use super::{ProfileInfo, SidecarNames, resolve_path, spawn_detached};

fn names(entries: &[&str]) -> Result<SidecarNames, String> {
    SidecarNames::resolve(entries)
}

#[test]
fn resolves_each_profile() {
    for suffix in ["", "-local", "-dev"] {
        let d = format!("binaries/skeind{suffix}");
        let t = format!("binaries/skein-tray{suffix}");
        let got = names(&["binaries/other", &t, &d]).unwrap();
        assert_eq!(got.daemon, format!("skeind{suffix}"));
        assert_eq!(got.tray, format!("skein-tray{suffix}"));
    }
}

#[test]
fn resolves_backslash_and_bare_entries() {
    let got = names(&["binaries\\skeind-dev", "skein-tray"]).unwrap();
    assert_eq!(got.daemon, "skeind-dev");
    assert_eq!(got.tray, "skein-tray");
}

#[test]
fn missing_or_odd_entries_error() {
    let e = names(&["binaries/skein-tray"]).unwrap_err();
    assert!(e.contains("skeind"), "{e}");
    let e = names(&["binaries/skeind"]).unwrap_err();
    assert!(e.contains("skein-tray"), "{e}");
    // Lookalikes are neither.
    assert!(names(&["binaries/skeindx", "binaries/skein-trayx"]).is_err());
    assert!(names(&["binaries/skeind-", "binaries/skein-tray-"]).is_err());
    assert!(names(&[]).is_err());
}

fn info(scheme: Option<&str>) -> ProfileInfo {
    ProfileInfo {
        identifier: "com.x.skein".into(),
        data_dir: PathBuf::from("data"),
        resource_dir: PathBuf::from("res"),
        log_dir: PathBuf::from("log"),
        scheme: scheme.map(str::to_owned),
        label: "Skein (dev)".into(),
    }
}

fn os(items: &[&str]) -> Vec<OsString> {
    items.iter().map(OsString::from).collect()
}

#[test]
fn daemon_args_exact() {
    assert_eq!(
        info(None).daemon_args(),
        os(&[
            "--identifier",
            "com.x.skein",
            "--data-dir",
            "data",
            "--resource-dir",
            "res",
            "--log-dir",
            "log"
        ])
    );
}

#[test]
fn tray_args_exact_and_need_a_scheme() {
    assert_eq!(
        info(Some("skein-dev")).tray_args().unwrap(),
        os(&[
            "--identifier",
            "com.x.skein",
            "--data-dir",
            "data",
            "--log-dir",
            "log",
            "--scheme",
            "skein-dev",
            "--label",
            "Skein (dev)"
        ])
    );
    assert!(info(None).tray_args().is_none());
}

#[test]
fn missing_file_is_a_clear_error() {
    let dir = tempfile::tempdir().unwrap();
    let e = resolve_path(dir.path(), "skeind").unwrap_err();
    assert!(e.contains("not found") && e.contains("skeind"), "{e}");
}

#[test]
fn existing_file_resolves_with_exe_suffix() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join(format!("skeind{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&file, b"binary").unwrap();
    assert_eq!(resolve_path(dir.path(), "skeind").unwrap(), file);
}

#[test]
fn zero_byte_placeholder_counts_as_not_built() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join(format!("skeind{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&file, b"").unwrap();
    let e = resolve_path(dir.path(), "skeind").unwrap_err();
    assert_eq!(
        e,
        format!(
            "helper executable {} is a build placeholder; run `node scripts/build-sidecars.mjs <dev|local|release>` in app/ (tauri dev and tauri build do this)",
            file.display()
        )
    );
}

#[test]
fn spawns_a_short_lived_program_detached() {
    #[cfg(windows)]
    let (program, args) = (
        PathBuf::from(std::env::var_os("COMSPEC").unwrap_or_else(|| "cmd.exe".into())),
        os(&["/C", "exit", "0"]),
    );
    #[cfg(unix)]
    let (program, args) = (PathBuf::from("true"), Vec::new());
    let pid = spawn_detached(&program, &args).unwrap();
    assert_ne!(pid, 0);
}
