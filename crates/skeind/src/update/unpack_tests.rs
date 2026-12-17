use super::*;
use flate2::Compression;
use flate2::write::GzEncoder;
use std::io::Write;

const TOP: &str = "skeind-1.0.0-linux-x86_64";

fn file(b: &mut tar::Builder<Vec<u8>>, path: &str, body: &[u8]) {
    let mut h = tar::Header::new_gnu();
    h.set_size(body.len() as u64);
    h.set_mode(0o755);
    h.set_entry_type(EntryType::Regular);
    // Set the bytes directly: `append_data` refuses hostile paths.
    h.as_old_mut().name[..path.len()].copy_from_slice(path.as_bytes());
    h.set_cksum();
    b.append(&h, body).unwrap();
}

fn symlink(b: &mut tar::Builder<Vec<u8>>, path: &str) {
    let mut h = tar::Header::new_gnu();
    h.set_size(0);
    h.set_entry_type(EntryType::Symlink);
    h.set_path(path).unwrap();
    h.set_link_name("/etc/passwd").unwrap();
    h.set_cksum();
    b.append(&h, &[][..]).unwrap();
}

fn gz(b: tar::Builder<Vec<u8>>) -> Vec<u8> {
    let raw = b.into_inner().unwrap();
    let mut e = GzEncoder::new(Vec::new(), Compression::fast());
    e.write_all(&raw).unwrap();
    e.finish().unwrap()
}

/// A package of `bin` (and a config and a unit file) under `top`, for the
/// tests of the update command.
pub(crate) fn package_of(top: &str, bin: &[u8]) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    file(&mut b, &format!("{top}/skeind"), bin);
    file(&mut b, &format!("{top}/harness-config/new.json"), b"{}");
    file(&mut b, &format!("{top}/units/skeind.service"), b"unit");
    gz(b)
}

fn good(extra: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
    let mut b = tar::Builder::new(Vec::new());
    file(&mut b, &format!("{TOP}/skeind"), b"binary");
    file(&mut b, &format!("{TOP}/harness-config/a/b.json"), b"{}");
    file(&mut b, &format!("{TOP}/units/skeind.service"), b"unit");
    file(&mut b, &format!("{TOP}/units/skeind.plist"), b"plist");
    extra(&mut b);
    gz(b)
}

fn refused(archive: &[u8]) {
    let dir = tempfile::tempdir().unwrap();
    let staging = dir.path().join("stage");
    assert!(unpack(archive, TOP, &staging).is_err());
    assert!(!staging.exists());
}

#[test]
fn well_formed_package_unpacks() {
    let dir = tempfile::tempdir().unwrap();
    let staging = dir.path().join("stage");
    fs::create_dir_all(&staging).unwrap();
    fs::write(staging.join("stale"), "x").unwrap();
    let root = unpack(&good(|_| {}), TOP, &staging).unwrap();
    assert_eq!(root, staging.join(TOP));
    assert_eq!(fs::read(root.join("skeind")).unwrap(), b"binary");
    assert_eq!(
        fs::read(root.join("harness-config/a/b.json")).unwrap(),
        b"{}"
    );
    assert_eq!(fs::read(root.join("units/skeind.plist")).unwrap(), b"plist");
    assert!(!staging.join("stale").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(root.join("skeind"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111);
    }
}

#[test]
fn entry_outside_top_dir_is_refused() {
    refused(&good(|b| file(b, "other/x", b"x")));
}

#[test]
fn dotdot_entry_is_refused() {
    refused(&good(|b| file(b, &format!("{TOP}/../evil"), b"x")));
}

#[test]
fn absolute_path_is_refused() {
    refused(&good(|b| file(b, "/tmp/evil", b"x")));
}

#[test]
fn symlink_entry_is_refused() {
    refused(&good(|b| symlink(b, &format!("{TOP}/units/link"))));
}

#[test]
fn missing_skeind_is_refused() {
    let mut b = tar::Builder::new(Vec::new());
    file(&mut b, &format!("{TOP}/harness-config/x"), b"x");
    file(&mut b, &format!("{TOP}/units/y"), b"y");
    refused(&gz(b));
}

#[test]
fn missing_harness_config_is_refused() {
    let mut b = tar::Builder::new(Vec::new());
    file(&mut b, &format!("{TOP}/skeind"), b"x");
    file(&mut b, &format!("{TOP}/units/y"), b"y");
    refused(&gz(b));
}

#[test]
fn non_gzip_is_refused() {
    refused(b"this is not a gzip stream at all");
}
