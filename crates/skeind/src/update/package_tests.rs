use super::*;

#[test]
fn archive_name_table() {
    let cases = [
        (
            "0.5.12",
            "linux-x86_64",
            "skeind-0.5.12-linux-x86_64.tar.gz",
        ),
        (
            "1.0.0",
            "macos-aarch64",
            "skeind-1.0.0-macos-aarch64.tar.gz",
        ),
        (
            "0.6.0-rc.1",
            "linux-x86_64",
            "skeind-0.6.0-rc.1-linux-x86_64.tar.gz",
        ),
    ];
    for (version, label, want) in cases {
        let v = semver::Version::parse(version).unwrap();
        assert_eq!(archive_name(&v, label), want);
    }
}

#[test]
fn host_label_is_a_known_label_or_none() {
    assert!(matches!(
        host_label(),
        None | Some("linux-x86_64" | "macos-aarch64")
    ));
}
