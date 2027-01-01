use super::{Key, Shape, key, parse, pre_disk};

const OUTSIDE: Result<(), &str> = Err("outside_remote_scope");

fn k(path: &str) -> Key {
    key(path).unwrap_or_else(|| panic!("no key: {path}"))
}

fn under(path: &str, root: &str) -> bool {
    k(path).is_under(&k(root))
}

#[test]
fn every_shape_is_recognized() {
    for (path, shape) in [
        (r"\\?\C:\a", Shape::VerbatimDisk),
        (r"\\?\UNC\server\share\a", Shape::VerbatimUnc),
        (r"\\?\unc\server\share", Shape::VerbatimUnc),
        (
            r"\\?\Volume{01234567-0000-0000-0000-000000000000}\a",
            Shape::VerbatimOther,
        ),
        (r"\\?\GLOBALROOT\Device\x", Shape::VerbatimOther),
        (r"\\?\C:", Shape::VerbatimOther),
        (r"\\.\C:\a", Shape::Device),
        (r"\\.\pipe\x", Shape::Device),
        ("//./C:/a", Shape::Device),
        ("//?/C:/a", Shape::Device),
        (r"\\?/C:\a", Shape::Device),
        (r"\/?\C:\a", Shape::Device),
        (r"\\server\share\a", Shape::Unc),
        ("//server/share/a", Shape::Unc),
        (r"\/server/share", Shape::Unc),
        (r"C:\a", Shape::Disk),
        ("c:/a", Shape::Disk),
        ("C:x", Shape::DriveRelative),
        ("C:", Shape::DriveRelative),
        (r"\x", Shape::Rooted),
        (r"\??\C:\a", Shape::VerbatimDisk),
        (r"\??\UNC\server\share\a", Shape::VerbatimUnc),
        (r"\??\Volume{x}\a", Shape::VerbatimOther),
        (r"\??x", Shape::Rooted),
        ("/??/C:/a", Shape::Rooted),
        ("/x", Shape::Rooted),
        (r"a\b", Shape::Relative),
        ("", Shape::Relative),
        ("\u{e9}:\\a", Shape::Relative),
    ] {
        assert_eq!(parse(path).shape, shape, "{path}");
    }
}

#[test]
fn verbatim_and_plain_spellings_have_one_key() {
    assert_eq!(k(r"\\?\C:\a\b"), k(r"C:\a\b"));
    assert_eq!(k(r"\\?\C:\a\b\"), k("c:/a//./b/"));
    assert_eq!(k(r"\\?\UNC\Server\Share\a"), k("//server/share/a"));
    assert_eq!(k(r"\??\C:\a"), k(r"C:\a"));
    assert_eq!(k(r"\??\UNC\server\share\a"), k(r"\\server\share\a"));
    assert!(k(r"\\?\C:\").is_root());
    assert!(k(r"C:\").is_root());
    assert!(k(r"\\server\share\").is_root());
    assert!(!k(r"C:\a").is_root());
}

#[test]
fn a_verbatim_path_compares_under_a_plain_root() {
    // Over the 260 characters where Windows keeps the prefix.
    let long = format!(r"\\?\C:\room\{}\file.rs", "d".repeat(300));
    assert!(under(&long, r"C:\room"));
    // Names that look like DOS devices keep it too.
    assert!(under(r"\\?\C:\room\aux.rs", r"C:\room"));
    assert!(under(r"\\?\C:\a\b", r"C:\a"));
    assert!(under(r"C:\a", r"\\?\C:\a"));
}

#[test]
fn drive_and_name_case_do_not_matter_and_names_are_whole() {
    assert!(under(r"c:\ROOM\x", r"C:\room"));
    assert!(under(r"C:\ws", r"C:\ws"));
    assert!(!under(r"C:\ws-evil", r"C:\ws"));
    assert!(!under(r"C:\ws", r"C:\ws\a"));
    assert!(!under(r"D:\ws", r"C:\ws"));
    assert!(!under(r"\\server\share2\a", r"\\server\share"));
}

#[test]
fn dot_dot_pops_in_a_plain_path_and_not_above_the_anchor() {
    assert_eq!(k(r"C:\room\a\..\..\other"), k(r"C:\other"));
    assert!(!under(r"C:\room\..\other", r"C:\room"));
    for path in [r"C:\..", r"C:\a\..\..\b", r"\\server\share\..\x"] {
        assert_eq!(key(path), None, "{path}");
    }
}

#[test]
fn shapes_without_a_drive_or_share_have_no_key() {
    for path in [
        r"\\.\C:\a",
        r"\\?\GLOBALROOT\x",
        "C:x",
        r"\x",
        "x",
        r"\\server",
        r"\\server\",
        r"\\\server\share",
        r"\\?\UNC\server",
    ] {
        assert_eq!(key(path), None, "{path}");
    }
}

#[test]
fn a_verbatim_path_that_means_something_else_without_its_prefix_is_refused() {
    for path in [
        r"\\?\C:\room\in\a/../../../secret.txt",
        r"\\?\C:\room\..\x",
        r"\\?\C:\room\.\x",
        r"\\?\C:\room\\x",
        r"\\?\C:\room\a/b",
        r"\\?\C:\room\\",
        r"\\?\UNC\server\share\..\x",
    ] {
        let parsed = parse(path);
        assert!(parsed.literal_hazard, "{path}");
        assert_eq!(parsed.key, None, "{path}");
        assert_eq!(pre_disk(path, &[k(r"C:\room")]), OUTSIDE, "{path}");
    }
}

#[test]
fn a_share_path_reaches_disk_only_under_a_root_on_that_share() {
    let spellings = [
        r"\\192.0.2.1\share\room\x",
        r"\\?\UNC\192.0.2.1\share\room\x",
        "//192.0.2.1/share/room/x",
    ];
    let disk_roots = [k(r"C:\room")];
    let on_the_share = [k(r"C:\room"), k(r"\\192.0.2.1\share\room")];
    for path in spellings {
        assert_eq!(pre_disk(path, &[]), OUTSIDE, "{path}");
        assert_eq!(pre_disk(path, &disk_roots), OUTSIDE, "{path}");
        assert_eq!(pre_disk(path, &on_the_share), Ok(()), "{path}");
    }
    for path in [
        r"\\192.0.2.1\share\x",
        r"\\192.0.2.1\other\room\x",
        r"\\192.0.2.2\share\room\x",
        r"\\192.0.2.1\share\room\..\x",
    ] {
        assert_eq!(pre_disk(path, &on_the_share), OUTSIDE, "{path}");
    }
}

#[test]
fn a_server_name_is_folded_in_ascii_only() {
    // U+212A, the Kelvin sign, lower-cases to `k`: another server.
    let roots = [k(r"\\khost\share")];
    assert_eq!(pre_disk("\\\\\u{212a}host\\share\\x", &roots), OUTSIDE);
    assert_eq!(pre_disk(r"\\KHOST\share\x", &roots), Ok(()));
}

#[test]
fn device_and_other_verbatim_paths_never_reach_disk() {
    let roots = [k(r"C:\a")];
    for path in [
        r"\\.\C:\a",
        r"\\.\pipe\x",
        "//./C:/a",
        "//?/C:/a",
        r"\\?\GLOBALROOT\Device\x",
        r"\\?\Volume{x}\a",
    ] {
        assert_eq!(pre_disk(path, &roots), OUTSIDE, "{path}");
    }
}

#[test]
fn disk_paths_reach_disk_and_others_are_not_absolute() {
    // Scope is decided later: the disk has its say on links.
    for path in [r"C:\anywhere", "d:/x", r"\\?\C:\anywhere"] {
        assert_eq!(pre_disk(path, &[]), Ok(()), "{path}");
    }
    for path in ["C:x", r"\x", "/x", "a/b", ""] {
        assert_eq!(pre_disk(path, &[]), Err("not_absolute"), "{path}");
    }
    assert_eq!(pre_disk(r"C:\..\x", &[]), OUTSIDE);
}

#[test]
fn names_fold_ascii_case_only() {
    assert_eq!(super::key(r"C:\Work\A"), super::key(r"c:\work\a"));
    for (odd, look_alike) in [
        ("\u{212A}it", "kit"),
        ("\u{212B}", "\u{e5}"),
        ("\u{1E9E}", "\u{df}"),
    ] {
        for prefix in [r"C:\work", r"\\?\C:\work", r"\\server\share"] {
            let odd = super::key(&format!(r"{prefix}\{odd}")).unwrap();
            let other = super::key(&format!(r"{prefix}\{look_alike}")).unwrap();
            assert_ne!(odd, other, "{prefix} {look_alike}");
        }
    }
}
