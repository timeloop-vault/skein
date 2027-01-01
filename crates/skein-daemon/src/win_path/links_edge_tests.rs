//! Where the screen's reading of a path meets Windows': trailing dots and
//! spaces, a `:` in a name, and a target that climbs after a mounted volume.

use super::links_tests::{never_asked_about_the_server, walk};

const OUTSIDE: Result<(), &str> = Err("outside_remote_scope");
const NOT_FOUND: Result<(), &str> = Err("not_found");

const SHARE: &str = r"\\192.0.2.1\share";
const VOLUME: &str = r"\??\Volume{01234567-89ab-cdef-0123-456789abcdef}\";

#[test]
fn a_folder_name_windows_would_trim_is_refused_before_any_lookup() {
    let to_share = [(r"C:\room\link", SHARE)];
    for path in [
        r"C:\room\link.\...",
        r"C:\room\link.\ ",
        r"C:\room\link.\x",
        r"C:\room\link \x",
        r"C:\gone\a.\b",
    ] {
        for links in [&to_share[..], &[]] {
            let (verdict, asked) = walk(path, &[r"C:\room"], links);
            assert_eq!(verdict, NOT_FOUND, "{path:?}");
            never_asked_about_the_server(&asked);
            assert_eq!(asked, Vec::<String>::new(), "{path:?}");
        }
    }
}

#[test]
fn a_last_name_of_only_dots_and_spaces_is_refused() {
    let to_share = [(r"C:\room\link", SHARE)];
    for path in [r"C:\room\link\...", r"C:\room\link\ ", r"C:\room\link\ . "] {
        for links in [&to_share[..], &[]] {
            let (verdict, asked) = walk(path, &[r"C:\room"], links);
            assert_eq!(verdict, NOT_FOUND, "{path:?}");
            never_asked_about_the_server(&asked);
        }
    }
}

#[test]
fn a_last_name_loses_all_its_trailing_dots_and_spaces() {
    let links = [(r"C:\room\link", SHARE)];
    for path in [r"C:\room\link. ", r"C:\room\link .. "] {
        let (verdict, asked) = walk(path, &[r"C:\room"], &links);
        assert_eq!(verdict, OUTSIDE, "{path:?}");
        assert_eq!(asked, [r"C:\room", r"C:\room\link"], "{path:?}");
    }
}

#[test]
fn a_name_after_a_link_stays_literal_in_a_verbatim_request() {
    let links = [(r"\\?\C:\room\l", r"C:\room\real")];
    let (verdict, asked) = walk(r"\\?\C:\room\l\y.\z", &[r"C:\room"], &links);
    assert_eq!(verdict, Ok(()));
    assert_eq!(
        asked[asked.len() - 2..],
        [r"C:\room\real\y.", r"C:\room\real\y.\z"],
        "{asked:?}"
    );
}

#[test]
fn a_folder_name_from_a_plain_target_that_windows_would_trim_is_refused() {
    for request in [r"C:\room\l", r"\\?\C:\room\l"] {
        let links = [(request, r"C:\room\b.\c")];
        let (verdict, _) = walk(request, &[r"C:\room"], &links);
        assert_eq!(verdict, NOT_FOUND, "{request}");
    }
}

#[test]
fn a_trimmed_last_name_with_more_written_after_it_is_refused() {
    for path in [
        r"C:\room\x \",
        r"C:\room\x.\",
        r"C:\room\x./",
        r"C:\room\x.\.",
        r"C:\room\x.\y\..",
    ] {
        assert_eq!(walk(path, &[], &[]).0, NOT_FOUND, "{path:?}");
    }
    let (verdict, asked) = walk(r"C:\room\x\", &[], &[]);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked, [r"C:\room", r"C:\room\x"]);
}

#[test]
fn a_name_that_dot_dot_removes_is_not_judged() {
    let (verdict, asked) = walk(r"C:\room\x.\..\y", &[], &[]);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked, [r"C:\room", r"C:\room\y"]);
}

#[test]
fn a_rooted_target_after_a_mounted_volume_is_refused() {
    let links = [(r"C:\room\mnt", VOLUME), (r"C:\room\mnt\l", r"\t")];
    let (verdict, asked) = walk(r"C:\room\mnt\l\a", &[], &links);
    assert_eq!(verdict, OUTSIDE);
    assert_eq!(asked, [r"C:\room", r"C:\room\mnt", r"C:\room\mnt\l"]);
}

#[test]
fn a_rooted_target_with_no_mounted_volume_before_it_starts_at_the_drive() {
    let links = [(r"C:\room\mnt\l", r"\t")];
    let (verdict, asked) = walk(r"C:\room\mnt\l\a", &[], &links);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked[asked.len() - 2..], [r"C:\t", r"C:\t\a"], "{asked:?}");
}

#[test]
fn a_name_with_a_colon_is_refused_before_any_lookup() {
    for path in [
        r"C:\room\link::$DATA",
        r"C:\room\link:stream\x",
        r"C:\room\link::$INDEX_ALLOCATION\x",
        r"\\?\C:\room\link::$DATA",
    ] {
        let links = [(r"C:\room\link", SHARE), (r"\\?\C:\room\link", SHARE)];
        let (verdict, asked) = walk(path, &[r"C:\room"], &links);
        assert_eq!(verdict, NOT_FOUND, "{path}");
        assert_eq!(asked, Vec::<String>::new(), "{path}");
    }
}

#[test]
fn a_colon_in_a_links_target_is_refused_before_the_target_is_looked_up() {
    let links = [(r"C:\room\l", r"C:\other\a:b\c")];
    let (verdict, asked) = walk(r"C:\room\l", &[r"C:\room"], &links);
    assert_eq!(verdict, NOT_FOUND);
    assert_eq!(asked, [r"C:\room", r"C:\room\l"]);
}

#[test]
fn the_colon_of_a_drive_is_not_part_of_a_name() {
    let (verdict, asked) = walk(r"C:\room\x", &[r"C:\room"], &[]);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked, [r"C:\room", r"C:\room\x"]);
}

#[test]
fn a_target_that_climbs_after_a_mounted_volume_is_refused() {
    for target in [r"..\x", r"..\..\x", "sub/../x"] {
        let links = [(r"C:\room\mnt", VOLUME), (r"C:\room\mnt\l", target)];
        let (verdict, asked) = walk(r"C:\room\mnt\l\a", &[], &links);
        assert_eq!(verdict, OUTSIDE, "{target}");
        assert_eq!(
            asked,
            [r"C:\room", r"C:\room\mnt", r"C:\room\mnt\l"],
            "{target}"
        );
    }
}

#[test]
fn a_target_that_only_descends_after_a_mounted_volume_is_walked() {
    let links = [(r"C:\room\mnt", VOLUME), (r"C:\room\mnt\l", r"sub\x")];
    let (verdict, asked) = walk(r"C:\room\mnt\l\a", &[], &links);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked.last().unwrap(), r"C:\room\mnt\sub\x\a", "{asked:?}");
}

#[test]
fn a_target_that_climbs_with_no_mounted_volume_before_it_is_resolved() {
    let links = [(r"C:\room\mnt\l", r"..\x")];
    let (verdict, asked) = walk(r"C:\room\mnt\l\a", &[], &links);
    assert_eq!(verdict, Ok(()));
    assert_eq!(
        asked[asked.len() - 2..],
        [r"C:\room\x", r"C:\room\x\a"],
        "{asked:?}"
    );
}

#[test]
fn a_target_name_stays_a_target_name_after_a_second_link() {
    let links = [
        (r"\\?\C:\room\l", r"C:\room\m\b.\c"),
        (r"C:\room\m", r"D:\n"),
    ];
    let (verdict, asked) = walk(r"\\?\C:\room\l", &[r"C:\room"], &links);
    assert_eq!(verdict, NOT_FOUND);
    assert_eq!(asked.last().unwrap(), r"D:\n", "{asked:?}");
}
