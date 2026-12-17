use super::*;

fn put(dir: &Path, rel: &str, body: &str) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, body).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn install(units: bool) -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    put(d.path(), "skeind", "old-bin");
    put(d.path(), "harness-config/old.json", "old");
    if units {
        put(d.path(), "units/old.service", "old");
    }
    d
}

fn stage(install_dir: &Path) -> PathBuf {
    let s = staging_path(install_dir).join("pkg");
    put(&s, "skeind", "new-bin");
    put(&s, "harness-config/new.json", "new");
    put(&s, "units/new.service", "new");
    s
}

#[test]
fn full_replace() {
    let d = install(true);
    let s = stage(d.path());
    replace(d.path(), &s).unwrap();
    let p = d.path();
    assert_eq!(fs::read_to_string(p.join("skeind")).unwrap(), "new-bin");
    assert_eq!(names(&p.join("harness-config")), ["new.json"]);
    assert_eq!(names(&p.join("units")), ["new.service"]);
    assert!(!p.join("harness-config.old").exists());
    assert!(!p.join("units.old").exists());
}

#[test]
fn missing_staged_binary_leaves_old_install() {
    let d = install(true);
    let s = stage(d.path());
    fs::remove_file(s.join("skeind")).unwrap();
    assert!(replace(d.path(), &s).is_err());
    let p = d.path();
    assert_eq!(fs::read_to_string(p.join("skeind")).unwrap(), "old-bin");
    assert_eq!(names(&p.join("harness-config")), ["old.json"]);
    assert_eq!(names(&p.join("units")), ["old.service"]);
    assert_eq!(
        names(p),
        [".update-staging", "harness-config", "skeind", "units"]
    );
}

#[test]
fn failed_binary_rename_puts_directories_back() {
    let d = install(true);
    let s = stage(d.path());
    // A directory in the binary's place makes the final rename fail.
    fs::remove_file(d.path().join("skeind")).unwrap();
    fs::create_dir(d.path().join("skeind")).unwrap();
    assert!(replace(d.path(), &s).is_err());
    let p = d.path();
    assert_eq!(names(&p.join("harness-config")), ["old.json"]);
    assert_eq!(names(&p.join("units")), ["old.service"]);
    assert!(!p.join("harness-config.old").exists());
}

#[test]
fn a_clean_rollback_keeps_the_plain_error() {
    let d = install(true);
    let s = stage(d.path());
    fs::remove_file(d.path().join("skeind")).unwrap();
    fs::create_dir(d.path().join("skeind")).unwrap();
    let err = replace(d.path(), &s).unwrap_err();
    assert!(err.starts_with("cannot replace skeind"), "{err}");
    assert!(!err.contains("inconsistent"), "{err}");
}

#[test]
fn a_failed_rollback_says_the_install_may_be_inconsistent() {
    // A rollback cannot be made to fail inside `replace` the same way on
    // Windows and Unix, so the failing step and the message are tested apart.
    let d = install(true);
    let s = stage(d.path());
    // `units` is listed as swapped but is not in the install directory.
    fs::remove_dir_all(d.path().join("units")).unwrap();
    let failed = undo(d.path(), &s, &["units"]).unwrap_err();
    assert!(failed.starts_with("units: "), "{failed}");
    let msg = with_rollback("cannot replace skeind: boom".to_owned(), Err(failed));
    assert!(msg.starts_with("cannot replace skeind: boom; rolling back also failed ("));
    assert!(
        msg.ends_with("the install may be inconsistent; run skeind update again"),
        "{msg}"
    );
    assert_eq!(
        with_rollback("cause".to_owned(), Ok(())),
        "cause",
        "a clean rollback adds nothing"
    );
}

#[test]
fn recover_restores_a_missing_directory() {
    let d = install(true);
    fs::rename(
        d.path().join("harness-config"),
        d.path().join("harness-config.old"),
    )
    .unwrap();
    recover(d.path());
    assert_eq!(names(&d.path().join("harness-config")), ["old.json"]);
    assert!(!d.path().join("harness-config.old").exists());
}

#[test]
fn recover_removes_leftover_old() {
    let d = install(true);
    put(d.path(), "units.old/x", "x");
    recover(d.path());
    assert!(!d.path().join("units.old").exists());
    assert_eq!(names(&d.path().join("units")), ["old.service"]);
}

#[test]
fn replace_without_existing_units() {
    let d = install(false);
    let s = stage(d.path());
    replace(d.path(), &s).unwrap();
    assert_eq!(names(&d.path().join("units")), ["new.service"]);
    assert_eq!(
        fs::read_to_string(d.path().join("skeind")).unwrap(),
        "new-bin"
    );
    assert!(!d.path().join("units.old").exists());
}
