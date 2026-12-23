use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::{ProfileInfo, SidecarNames, resolve_helper_path, resolve_path, spawn_detached};

fn names(entries: &[&str]) -> Result<SidecarNames, String> {
    SidecarNames::resolve(entries, false)
}

fn names_deriving(entries: &[&str]) -> Result<SidecarNames, String> {
    SidecarNames::resolve(entries, true)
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

#[test]
fn tray_name_derives_from_a_daemon_only_entry() {
    for suffix in ["", "-local", "-dev"] {
        let got = names_deriving(&[&format!("binaries/skeind{suffix}")]).unwrap();
        assert_eq!(got.daemon, format!("skeind{suffix}"));
        assert_eq!(got.tray, format!("skein-tray{suffix}"));
    }
    assert!(names_deriving(&["binaries/skein-tray"]).is_err());
}

#[test]
fn explicit_tray_entry_wins_over_derivation() {
    let entries = ["binaries/skeind-local", "binaries/skein-tray-dev"];
    assert_eq!(names(&entries).unwrap().tray, "skein-tray-dev");
    assert_eq!(names_deriving(&entries).unwrap().tray, "skein-tray-dev");
}

fn bundle(contents_bytes: Option<&[u8]>) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let exe_dir = root.path().join("Skein.app/Contents/MacOS");
    std::fs::create_dir_all(&exe_dir).unwrap();
    let helpers = root.path().join("Skein.app/Contents/Helpers");
    std::fs::create_dir_all(&helpers).unwrap();
    let helper = helpers.join("skein-tray");
    if let Some(bytes) = contents_bytes {
        std::fs::write(&helper, bytes).unwrap();
    }
    (root, exe_dir, helper)
}

fn beside(exe_dir: &std::path::Path) -> PathBuf {
    let path = exe_dir.join(format!("skein-tray{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&path, b"x").unwrap();
    path
}

#[test]
fn helper_path_prefers_contents_helpers_in_a_bundle() {
    let (_root, exe_dir, helper) = bundle(Some(b"x"));
    beside(&exe_dir);
    assert_eq!(
        resolve_helper_path(&exe_dir, "skein-tray", true).unwrap(),
        helper
    );
}

#[test]
fn helper_path_falls_back_beside_the_exe_when_helpers_file_is_missing_or_empty() {
    for contents in [None, Some(&b""[..])] {
        let (_root, exe_dir, _helper) = bundle(contents);
        let expected = beside(&exe_dir);
        assert_eq!(
            resolve_helper_path(&exe_dir, "skein-tray", true).unwrap(),
            expected
        );
    }
    let (_root, exe_dir, _helper) = bundle(None);
    let e = resolve_helper_path(&exe_dir, "skein-tray", true).unwrap_err();
    assert!(e.contains("MacOS"), "{e}");
}

#[test]
fn helper_path_is_unchanged_outside_a_bundle_or_when_not_preferred() {
    let (_root, exe_dir, _helper) = bundle(Some(b"x"));
    let expected = beside(&exe_dir);
    assert_eq!(
        resolve_helper_path(&exe_dir, "skein-tray", false).unwrap(),
        expected
    );
    // Not a bundle layout: a Helpers dir next to a plain exe dir is ignored.
    let root = tempfile::tempdir().unwrap();
    let plain = root.path().join("debug");
    std::fs::create_dir_all(&plain).unwrap();
    std::fs::create_dir_all(root.path().join("Helpers")).unwrap();
    std::fs::write(root.path().join("Helpers/skein-tray"), b"x").unwrap();
    let expected = beside(&plain);
    assert_eq!(
        resolve_helper_path(&plain, "skein-tray", true).unwrap(),
        expected
    );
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
fn daemon_args_exact_with_a_scheme() {
    assert_eq!(
        info(Some("skein-dev")).daemon_args(),
        os(&[
            "--identifier",
            "com.x.skein",
            "--data-dir",
            "data",
            "--resource-dir",
            "res",
            "--log-dir",
            "log",
            "--link-scheme",
            "skein-dev"
        ])
    );
}

#[test]
fn tray_args_exact_and_need_a_scheme() {
    assert_eq!(
        info(Some("skein-dev"))
            .tray_args(Path::new("/app/skein-app"))
            .unwrap(),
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
            "Skein (dev)",
            "--app-exe",
            "/app/skein-app"
        ])
    );
    assert!(info(None).tray_args(Path::new("/app/skein-app")).is_none());
}

#[cfg(windows)]
const ABS_IMAGE: &str = "C:\\apps\\Skein.AppImage";
#[cfg(not(windows))]
const ABS_IMAGE: &str = "/apps/Skein.AppImage";

fn app_exe_arg(appimage: Option<&str>) -> OsString {
    let exe = super::tray_app_exe(
        PathBuf::from("mount/skein-app"),
        appimage.map(OsString::from),
    );
    let args = info(Some("skein-dev")).tray_args(&exe).unwrap();
    let at = args.iter().position(|a| a == "--app-exe").unwrap();
    args[at + 1].clone()
}

#[test]
fn tray_app_exe_prefers_an_absolute_appimage() {
    assert_eq!(app_exe_arg(Some(ABS_IMAGE)), OsString::from(ABS_IMAGE));
}

#[test]
fn tray_app_exe_falls_back_to_current_exe() {
    for appimage in [None, Some(""), Some("relative/Skein.AppImage")] {
        assert_eq!(app_exe_arg(appimage), OsString::from("mount/skein-app"));
    }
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
