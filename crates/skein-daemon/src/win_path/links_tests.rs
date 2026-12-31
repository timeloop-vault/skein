use std::collections::HashMap;

use super::{Entry, Key, key, screen_links, verbatim_spelling};

const OUTSIDE: Result<(), &str> = Err("outside_remote_scope");

/// Screens `path` against a disk that holds `links` as (where, target) and
/// plain folders everywhere else, except below a name `gone`. Returns the
/// verdict and every prefix that was looked up.
pub(super) fn walk(
    path: &str,
    roots: &[&str],
    links: &[(&str, &str)],
) -> (Result<(), &'static str>, Vec<String>) {
    let roots: Vec<Key> = roots.iter().map(|r| key(r).unwrap()).collect();
    let links: HashMap<&str, &str> = links.iter().copied().collect();
    let mut asked = Vec::new();
    let verdict = screen_links(path, &roots, |prefix| {
        asked.push(prefix.to_owned());
        Ok(match links.get(prefix) {
            Some(target) => Entry::Link((*target).to_owned()),
            None if prefix.ends_with(r"\gone") => Entry::Missing,
            None => Entry::Plain,
        })
    });
    (verdict, asked)
}

pub(super) fn never_asked_about_the_server(asked: &[String]) {
    assert!(asked.iter().all(|p| !p.contains("192.0.2.1")), "{asked:?}");
}

#[test]
fn a_link_in_the_middle_to_a_share_is_refused_without_looking_there() {
    for target in [
        r"\\192.0.2.1\share",
        r"\??\UNC\192.0.2.1\share\x",
        r"\\?\UNC\192.0.2.1\share",
        "//192.0.2.1/share",
    ] {
        let (verdict, asked) = walk(
            r"C:\room\link\a\b",
            &[r"C:\room"],
            &[(r"C:\room\link", target)],
        );
        assert_eq!(verdict, OUTSIDE, "{target}");
        assert_eq!(asked, [r"C:\room", r"C:\room\link"], "{target}");
        never_asked_about_the_server(&asked);
    }
}

#[test]
fn a_link_as_the_last_part_is_screened_too() {
    let links = [(r"C:\room\link", r"\\192.0.2.1\share")];
    let (verdict, asked) = walk(r"C:\room\link", &[r"C:\room"], &links);
    assert_eq!(verdict, OUTSIDE);
    never_asked_about_the_server(&asked);
}

#[test]
fn a_link_to_a_device_or_into_a_volume_is_refused() {
    for target in [
        r"\\.\pipe\x",
        r"\\?\GLOBALROOT\Device\x",
        r"\??\Volume{01234567-0000-0000-0000-000000000000}\sub",
        r"\\?\Volume{01234567-0000-0000-0000-000000000000}\sub",
        r"\??\Volume{not-a-guid}\",
        r"\??\Volume{01234567-0000-0000-0000-000000000000}\\",
        "D:x",
    ] {
        let links = [(r"C:\room\link", target)];
        let (verdict, asked) = walk(r"C:\room\link\a", &[r"C:\room"], &links);
        assert_eq!(verdict, OUTSIDE, "{target}");
        assert_eq!(asked.len(), 2, "{target}: {asked:?}");
    }
}

#[test]
fn a_link_to_another_disk_folder_passes_and_its_target_is_walked() {
    for target in [r"D:\other", r"\??\D:\other"] {
        let links = [(r"C:\room\link", target)];
        let (verdict, asked) = walk(r"C:\room\link\a", &[r"C:\room"], &links);
        assert_eq!(verdict, Ok(()), "{target}");
        let last = asked.last().unwrap();
        assert!(last.ends_with(r"D:\other\a"), "{asked:?}");
    }
}

#[test]
fn a_relative_or_rooted_target_starts_at_the_links_folder_or_drive() {
    for (target, end) in [
        (r"..\..\elsewhere", r"C:\elsewhere\z"),
        (r".\near", r"C:\a\b\near\z"),
        (r"\top", r"C:\top\z"),
    ] {
        let links = [(r"C:\a\b\link", target)];
        let (verdict, asked) = walk(r"C:\a\b\link\z", &[], &links);
        assert_eq!(verdict, Ok(()), "{target}");
        assert_eq!(asked.last().unwrap(), end, "{target}");
    }
    // Above the drive there is nothing to name.
    let (verdict, _) = walk(r"C:\link\z", &[], &[(r"C:\link", r"..\x")]);
    assert_eq!(verdict, OUTSIDE);
    let links = [(r"\\?\C:\a\link", r"..\b")];
    let (verdict, asked) = walk(r"\\?\C:\a\link", &[], &links);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked.last().unwrap(), r"C:\b");
}

#[test]
fn a_chain_of_links_is_screened_hop_by_hop() {
    let links = [
        (r"C:\room\a", r"C:\room\b"),
        (r"C:\room\b", r"\\192.0.2.1\share"),
    ];
    let (verdict, asked) = walk(r"C:\room\a\x", &[r"C:\room"], &links);
    assert_eq!(verdict, OUTSIDE);
    never_asked_about_the_server(&asked);
}

#[test]
fn a_loop_ends_at_the_hop_limit() {
    let links = [(r"C:\a", r"C:\b"), (r"C:\b", r"C:\a")];
    let (verdict, asked) = walk(r"C:\a\x", &[], &links);
    assert_eq!(verdict, Err("unreadable"));
    assert_eq!(asked.len(), 33);
}

#[test]
fn a_link_to_the_share_a_root_is_on_passes() {
    let links = [(r"C:\room\link", r"\??\UNC\192.0.2.1\share\ws\sub")];
    let roots = [r"C:\room", r"\\192.0.2.1\share\ws"];
    let (verdict, asked) = walk(r"C:\room\link\x", &roots, &links);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked.last().unwrap(), r"\\?\UNC\192.0.2.1\share\ws\sub\x");
}

#[test]
fn a_missing_part_ends_the_walk() {
    let (verdict, asked) = walk(r"C:\room\gone\a\b", &[], &[]);
    assert_eq!(verdict, Ok(()));
    assert_eq!(asked, [r"C:\room", r"C:\room\gone"]);
}

#[test]
fn the_prefixes_are_the_path_as_windows_reads_it() {
    let (_, asked) = walk("c:/a/./b/../c", &[], &[]);
    assert_eq!(asked, [r"c:\a", r"c:\a\c"]);
    // A folder name Windows would trim when it ends the path.
    assert_eq!(walk(r"C:\a \b", &[], &[]).0, Err("not_found"));
    assert_eq!(walk(r"\\?\C:\a \b", &[], &[]).0, Ok(()));
}

#[test]
fn a_lookup_failure_is_the_verdict() {
    let verdict = screen_links(r"C:\a\b", &[], |_| Err("permission_denied"));
    assert_eq!(verdict, Err("permission_denied"));
}

#[test]
fn a_path_that_may_not_reach_disk_is_never_looked_up() {
    let (verdict, asked) = walk(r"\\192.0.2.1\share\x", &[], &[]);
    assert_eq!(verdict, OUTSIDE);
    assert_eq!(asked, Vec::<String>::new());
}

#[test]
fn a_mounted_volume_is_walked_as_a_folder() {
    for target in [
        r"\??\Volume{01234567-89ab-cdef-0123-456789ABCDEF}\",
        r"\\?\Volume{01234567-89ab-cdef-0123-456789abcdef}",
    ] {
        let links = [(r"C:\mnt\dev", target)];
        let (verdict, asked) = walk(r"C:\mnt\dev\room\a", &[], &links);
        assert_eq!(verdict, Ok(()), "{target}");
        assert_eq!(
            asked,
            [
                r"C:\mnt",
                r"C:\mnt\dev",
                r"C:\mnt\dev\room",
                r"C:\mnt\dev\room\a"
            ],
            "{target}"
        );
    }
    // A link below the mount point is still screened.
    let links = [
        (
            r"C:\mnt\dev",
            r"\??\Volume{01234567-89ab-cdef-0123-456789abcdef}\",
        ),
        (r"C:\mnt\dev\link", r"\\192.0.2.1\share"),
    ];
    let (verdict, asked) = walk(r"C:\mnt\dev\link\a", &[], &links);
    assert_eq!(verdict, OUTSIDE);
    never_asked_about_the_server(&asked);
}

#[test]
fn a_link_to_an_nt_namespace_path_is_refused_without_looking_there() {
    for target in [
        r"\Device\Mup\192.0.2.1\share",
        r"\DosDevices\UNC\192.0.2.1\share",
        r"\GLOBAL??\UNC\192.0.2.1\share",
        r"\GLOBALROOT\Device\Mup\192.0.2.1\share",
        r"\device\mup\192.0.2.1\share",
        r"\\?\GLOBALROOT\Device\Mup\192.0.2.1\share",
    ] {
        let links = [(r"C:\room\link", target)];
        let (verdict, asked) = walk(r"C:\room\link\a", &[r"C:\room"], &links);
        assert_eq!(verdict, OUTSIDE, "{target}");
        assert_eq!(asked, [r"C:\room", r"C:\room\link"], "{target}");
    }
}

#[test]
fn the_last_name_is_asked_about_as_windows_reads_it() {
    let links = [(r"C:\room\link", r"\\192.0.2.1\share")];
    for path in [r"C:\room\link.", r"C:\room\link . "] {
        let (verdict, asked) = walk(path, &[], &links);
        assert_eq!(verdict, OUTSIDE, "{path}");
        assert_eq!(asked.last().unwrap(), r"C:\room\link", "{path}");
    }
    let (_, asked) = walk(r"\\?\C:\room\link.", &[], &[]);
    assert_eq!(asked.last().unwrap(), r"\\?\C:\room\link.");
    // A link's target is stored literally.
    let links = [(r"C:\a", "b.")];
    let (_, asked) = walk(r"C:\a", &[], &links);
    assert_eq!(asked.last().unwrap(), r"C:\b.");
}

#[test]
fn a_lookup_is_spelled_literally() {
    for (path, want) in [
        (r"C:\room\aux", r"\\?\C:\room\aux"),
        ("c:/room/./x/../nul.txt", r"\\?\c:\room\nul.txt"),
        (r"C:\", r"\\?\C:\"),
        (r"\\server\share\ws\con", r"\\?\UNC\server\share\ws\con"),
        ("//server/share/a", r"\\?\UNC\server\share\a"),
        (r"\\?\C:\a.\b", r"\\?\C:\a.\b"),
        (r"\\?\UNC\server\share\a", r"\\?\UNC\server\share\a"),
        (r"\??\C:\a", r"\??\C:\a"),
    ] {
        assert_eq!(verbatim_spelling(path), want, "{path}");
    }
}
