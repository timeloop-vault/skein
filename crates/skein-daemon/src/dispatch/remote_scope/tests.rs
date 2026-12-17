use std::fs;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

use super::RemoteScope;
#[cfg(windows)]
use super::link_support::make_junction;
use super::link_support::make_symlink;

struct Fixture {
    _tmp: TempDir,
    base: PathBuf,
    root: PathBuf,
    room: PathBuf,
    outside: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = TempDir::new().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let root = base.join("work").join("a");
    let room_dir = base.join("rooms").join("r1");
    let outside = base.join("outside");
    for d in [&root, &room_dir, &outside, &base.join("work").join("ab")] {
        fs::create_dir_all(d).unwrap();
    }
    Fixture {
        _tmp: tmp,
        base,
        root,
        room: room_dir,
        outside,
    }
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn scope(f: &Fixture) -> RemoteScope {
    RemoteScope::new(Some(&f.root), &[s(&f.room)])
}

#[test]
fn inside_the_root_is_accepted_by_both() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.root);
    assert_eq!(sc.check_scoped(&p).unwrap(), f.root);
    assert_eq!(sc.check_root(&p).unwrap(), f.root);
}

#[test]
fn a_room_folder_outside_the_root_is_scoped_but_not_root() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.room);
    assert_eq!(sc.check_scoped(&p).unwrap(), f.room);
    assert_eq!(sc.check_root(&p).unwrap_err(), "outside_workspace_root");
}

#[test]
fn outside_everything_is_refused() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.outside);
    assert_eq!(sc.check_scoped(&p).unwrap_err(), "outside_remote_scope");
    assert_eq!(sc.check_root(&p).unwrap_err(), "outside_workspace_root");
}

#[test]
fn dot_dot_escape_of_an_existing_target_is_refused() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.root.join("..").join("..").join("outside"));
    assert_eq!(sc.check_scoped(&p).unwrap_err(), "outside_remote_scope");
    assert_eq!(sc.check_root(&p).unwrap_err(), "outside_workspace_root");
}

#[test]
fn dot_dot_in_a_nonexistent_path_is_refused() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.root.join("new").join("..").join("x.txt"));
    assert_eq!(sc.check_scoped(&p).unwrap_err(), "not_found");
    assert_eq!(sc.check_root(&p).unwrap_err(), "not_found");
    let escape = s(&f
        .root
        .join("new")
        .join("..")
        .join("..")
        .join("outside")
        .join("x"));
    assert!(sc.check_scoped(&escape).is_err());
}

#[test]
fn a_shared_prefix_sibling_is_not_under_the_root_or_a_room() {
    let f = fixture();
    let sibling = f.base.join("work").join("ab");
    let sc = scope(&f);
    let p = s(&sibling);
    assert_eq!(sc.check_scoped(&p).unwrap_err(), "outside_remote_scope");
    assert_eq!(sc.check_root(&p).unwrap_err(), "outside_workspace_root");
    // And the same against a room named like a prefix of its sibling.
    let room2 = f.base.join("rooms").join("r1x");
    fs::create_dir_all(&room2).unwrap();
    assert_eq!(
        sc.check_scoped(&s(&room2)).unwrap_err(),
        "outside_remote_scope"
    );
}

#[test]
fn a_nonexistent_path_under_the_root_resolves_under_the_canonical_root() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.root.join("wt").join("new").join("file.txt"));
    let got = sc.check_root(&p).unwrap();
    assert!(got.starts_with(&f.root));
    assert_eq!(got, f.root.join("wt").join("new").join("file.txt"));
    assert_eq!(sc.check_scoped(&p).unwrap(), got);
}

#[test]
fn a_nonexistent_path_outside_is_refused() {
    let f = fixture();
    let sc = scope(&f);
    let p = s(&f.outside.join("nope").join("x"));
    assert_eq!(sc.check_scoped(&p).unwrap_err(), "outside_remote_scope");
    assert_eq!(sc.check_root(&p).unwrap_err(), "outside_workspace_root");
}

#[test]
fn a_relative_request_path_is_not_absolute() {
    let f = fixture();
    let sc = scope(&f);
    assert_eq!(sc.check_scoped("some/dir").unwrap_err(), "not_absolute");
    assert_eq!(sc.check_root("some/dir").unwrap_err(), "not_absolute");
    assert_eq!(
        sc.check_review("relative", "x", false).unwrap_err(),
        "not_absolute"
    );
}

#[test]
fn a_relative_room_cwd_is_ignored() {
    let f = fixture();
    let here = std::env::current_dir().unwrap();
    let sc = RemoteScope::new(Some(&f.root), &[".".to_owned(), String::new()]);
    assert_eq!(
        sc.check_scoped(&s(&here)).unwrap_err(),
        "outside_remote_scope"
    );
}

#[test]
fn a_room_folder_that_no_longer_exists_still_counts() {
    let f = fixture();
    let gone = f.base.join("rooms").join("gone-wt");
    let sc = RemoteScope::new(Some(&f.root), &[s(&gone)]);
    assert_eq!(sc.check_scoped(&s(&gone)).unwrap(), gone);
    assert_eq!(
        sc.check_scoped(&s(&gone.join("sub").join("x"))).unwrap(),
        gone.join("sub").join("x")
    );
    // Its sibling is still outside.
    let sibling = f.base.join("rooms").join("gone-wt2");
    assert_eq!(
        sc.check_scoped(&s(&sibling)).unwrap_err(),
        "outside_remote_scope"
    );
}

#[test]
fn without_a_root() {
    let f = fixture();
    let sc = RemoteScope::new(None, &[s(&f.room)]);
    assert_eq!(sc.check_root(&s(&f.room)).unwrap_err(), "no_workspace_root");
    assert_eq!(
        sc.check_scoped(&s(&f.outside)).unwrap_err(),
        "no_workspace_root"
    );
    assert_eq!(sc.check_scoped(&s(&f.room)).unwrap(), f.room);
}

#[test]
fn review_accepts_nested_and_refuses_escapes() {
    let f = fixture();
    let sc = scope(&f);
    fs::write(f.outside.join("outside.txt"), "x").unwrap();
    fs::write(f.room.parent().unwrap().join("sibling.txt"), "x").unwrap();
    let base = s(&f.room);
    let got = sc.check_review(&base, "src/new/lib.rs", false).unwrap();
    assert_eq!(got, f.room.join("src").join("new").join("lib.rs"));
    // Existing targets outside the folder: `relative_key` refuses any `..`.
    for rel in [
        "../../outside/outside.txt",
        "../sibling.txt",
        "x/../../sibling.txt",
        "../outside.txt",
    ] {
        assert_eq!(
            sc.check_review(&base, rel, false).unwrap_err(),
            "not_relative",
            "{rel}"
        );
    }
}

#[test]
fn review_refuses_backslash_escapes_and_absolute_paths() {
    let f = fixture();
    let sc = scope(&f);
    fs::write(f.outside.join("outside.txt"), "x").unwrap();
    let base = s(&f.room);
    for rel in [
        "x\\..\\..\\..\\outside\\outside.txt".to_owned(),
        "..\\..\\outside\\outside.txt".to_owned(),
        s(&f.outside.join("outside.txt")),
        s(&f.root.join("somefile")),
    ] {
        let err = sc.check_review(&base, &rel, false).unwrap_err();
        assert_eq!(err, "not_relative", "{rel}");
    }
    // Under the folder itself, an absolute path is its own key.
    let inside = s(&f.room.join("a").join("b.txt"));
    assert_eq!(
        sc.check_review(&base, &inside, false).unwrap(),
        f.room.join("a").join("b.txt")
    );
    assert_eq!(
        sc.check_review(&base, &inside, true).unwrap_err(),
        "not_relative"
    );
    assert!(sc.check_review(&base, "src/x.rs", true).is_ok());
    assert_eq!(
        sc.check_review(&base, "src\\x.rs", true).unwrap_err(),
        "not_relative"
    );
}

#[test]
fn an_absolute_review_path_in_another_scoped_room_is_refused() {
    let f = fixture();
    let other = f.base.join("rooms").join("r2");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("a.txt"), "x").unwrap();
    let sc = RemoteScope::new(Some(&f.root), &[s(&f.room), s(&other)]);
    let p = s(&other.join("a.txt"));
    assert!(sc.check_scoped(&p).is_ok());
    assert_eq!(
        sc.check_review(&s(&f.room), &p, false).unwrap_err(),
        "not_relative"
    );
}

#[test]
fn a_filesystem_root_room_does_not_widen_the_scope() {
    let f = fixture();
    let fs_root = f.base.ancestors().last().unwrap().to_path_buf();
    let cwds = [s(&fs_root), s(&f.room)];
    let outside = s(&f.outside);
    let with_root = RemoteScope::new(Some(&f.root), &cwds);
    assert_eq!(
        with_root.check_scoped(&outside).unwrap_err(),
        "outside_remote_scope"
    );
    assert_eq!(with_root.check_scoped(&s(&f.room)).unwrap(), f.room);
    let no_root = RemoteScope::new(None, &cwds);
    assert_eq!(
        no_root.check_scoped(&outside).unwrap_err(),
        "no_workspace_root"
    );
    assert_eq!(no_root.check_scoped(&s(&f.room)).unwrap(), f.room);
}

// --- links -----------------------------------------------------------------

/// One link under the root pointing outside: nothing through it is accepted.
fn assert_link_is_refused(f: &Fixture, link: &Path) {
    let sc = scope(f);
    fs::write(f.outside.join("secret.txt"), "x").unwrap();
    let cases = [
        s(link),
        s(&link.join("secret.txt")),
        // A file about to be written through the link.
        s(&link.join("new.txt")),
        s(&link.join("deep").join("new.txt")),
    ];
    for p in &cases {
        assert_eq!(
            sc.check_scoped(p).unwrap_err(),
            "outside_remote_scope",
            "{p}"
        );
        assert_eq!(
            sc.check_root(p).unwrap_err(),
            "outside_workspace_root",
            "{p}"
        );
    }
    // And relative to a folder (the review file shape).
    let base = s(&f.root);
    assert!(sc.check_review(&base, "link/new.txt", false).is_err());
    assert!(sc.check_review(&base, "link/secret.txt", false).is_err());
}

#[test]
fn a_directory_symlink_out_of_the_root_is_refused() {
    let f = fixture();
    let link = f.root.join("link");
    if !make_symlink(&f.outside, &link) {
        eprintln!("skipped: cannot create a directory symlink here");
        return;
    }
    eprintln!("ran: directory symlink");
    assert_link_is_refused(&f, &link);
}

#[cfg(windows)]
#[test]
fn a_junction_out_of_the_root_is_refused() {
    let f = fixture();
    let link = f.root.join("link");
    if !make_junction(&f.outside, &link) {
        eprintln!("skipped: cannot create a junction here");
        return;
    }
    eprintln!("ran: junction");
    assert_link_is_refused(&f, &link);
}

#[test]
fn a_link_inside_the_scope_to_inside_is_accepted() {
    let f = fixture();
    fs::create_dir_all(f.root.join("real")).unwrap();
    let link = f.root.join("alias");
    if !make_symlink(&f.root.join("real"), &link) {
        eprintln!("skipped: cannot create a directory symlink here");
        return;
    }
    let sc = scope(&f);
    let got = sc.check_root(&s(&link.join("n.txt"))).unwrap();
    assert_eq!(got, f.root.join("real").join("n.txt"));
}

#[test]
fn a_dangling_symlink_component_is_refused() {
    let f = fixture();
    let link = f.root.join("dangling");
    if !make_symlink(&f.base.join("does-not-exist"), &link) {
        eprintln!("skipped: cannot create a directory symlink here");
        return;
    }
    let sc = scope(&f);
    assert!(sc.check_scoped(&s(&link)).is_err());
    assert!(sc.check_scoped(&s(&link.join("x.txt"))).is_err());
    assert!(sc.check_root(&s(&link.join("x.txt"))).is_err());
}

#[cfg(windows)]
#[test]
fn a_new_segment_ending_in_a_dot_or_space_is_refused_on_windows() {
    let f = fixture();
    let sc = scope(&f);
    for tail in ["new. ", "new.", "new ", "a.\\b"] {
        let p = format!("{}\\{tail}", s(&f.root));
        assert_eq!(sc.check_scoped(&p).unwrap_err(), "not_found", "{p:?}");
    }
    // A plain new name is still fine.
    assert!(sc.check_scoped(&format!("{}\\new", s(&f.root))).is_ok());
}
