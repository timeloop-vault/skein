use super::*;
use crate::db::{Harness, Room};
use tempfile::TempDir;

fn db_with_room_at(cwd: &Path) -> (TempDir, Database) {
    let db_dir = TempDir::new().unwrap();
    let db = Database::open(&db_dir.path().join("test.db")).unwrap();
    let room = Room {
        id: "r1".into(),
        name: "room".into(),
        task: String::new(),
        status: "idle".into(),
        badge: 0,
        harnesses: Vec::<Harness>::new(),
        active_harness_id: String::new(),
        cwd: Some(cwd.to_string_lossy().into_owned()),
        branch: None,
        repo: None,
        archived: None,
        repo_root: None,
        attention: None,
        created_by: None,
        closed_by: None,
        todos: None,
        revision: 0,
        retired: None,
        repo_identity: None,
        gate: None,
    };
    db.save_all(&[room]).unwrap();
    (db_dir, db)
}

/// `<tmp>/room/sub/shot.png`, `<tmp>/outside.txt`; the room is `<tmp>/room`.
fn tree() -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let room = dir.path().join("room");
    std::fs::create_dir_all(room.join("sub")).unwrap();
    std::fs::write(room.join("sub/shot.png"), b"png").unwrap();
    std::fs::write(dir.path().join("outside.txt"), b"x").unwrap();
    (dir, room)
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// The room-folder set for rooms at `cwds`, as a request would load it.
fn roots(cwds: &[&Path]) -> Roots {
    Roots::from_cwds(&cwds.iter().map(|p| s(p)).collect::<Vec<_>>())
}

/// Directory link at `link` to `target`. Unix: a symlink. Windows: a symlink,
/// else a junction; `false` when neither can be made (the test then skips).
fn dir_link(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).expect("symlink");
        true
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(target, link).is_ok()
            || std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .is_ok_and(|o| o.status.success())
    }
}

#[test]
fn absolute_path_that_exists_resolves_to_itself() {
    let (dir, room) = tree();
    let abs = dir.path().join("room/sub/shot.png");
    assert_eq!(
        roots(&[&room]).resolve(Path::new("/nowhere"), None, abs.to_str().unwrap()),
        Some(abs)
    );
}

#[test]
fn relative_path_resolves_against_cwd() {
    let (_dir, room) = tree();
    let r = roots(&[&room]);
    assert_eq!(
        r.resolve(&room, None, "sub/shot.png"),
        Some(room.join("sub/shot.png"))
    );
    assert_eq!(
        r.resolve(&room, None, "./sub/../sub/shot.png"),
        Some(room.join("./sub/../sub/shot.png"))
    );
}

#[test]
fn directories_resolve_too() {
    let (_dir, room) = tree();
    assert_eq!(
        roots(&[&room]).resolve(&room, None, "sub"),
        Some(room.join("sub"))
    );
}

#[test]
fn missing_paths_do_not_resolve() {
    let (_dir, room) = tree();
    let r = roots(&[&room]);
    assert_eq!(r.resolve(&room, None, "and/or"), None);
    assert_eq!(r.resolve(&room, None, "sub/missing.png"), None);
}

#[test]
fn tilde_resolves_against_home_and_needs_one() {
    let (_dir, room) = tree();
    let r = roots(&[&room]);
    assert_eq!(
        r.resolve(Path::new("/nowhere"), Some(&room), "~/sub/shot.png"),
        Some(room.join("sub/shot.png"))
    );
    assert_eq!(
        r.resolve(Path::new("/nowhere"), None, "~/sub/shot.png"),
        None
    );
}

#[test]
fn relative_cwd_never_yields_a_relative_path() {
    assert_eq!(roots(&[]).resolve(Path::new(""), None, "Cargo.toml"), None);
}

#[test]
fn files_rel_cases() {
    let (dir, _) = tree();
    let root = dir.path().join("root");
    std::fs::create_dir_all(root.join("sub/d")).unwrap();
    std::fs::write(root.join("sub/a.txt"), b"x").unwrap();
    let outside = dir.path().join("outside.txt");
    assert_eq!(
        file_rel_in_root(&root, &root.join("sub/a.txt")),
        Some("sub/a.txt".to_string())
    );
    assert_eq!(file_rel_in_root(&root, &root.join("sub/d")), None);
    assert_eq!(file_rel_in_root(&root, &outside), None);
    assert_eq!(file_rel_in_root(&root, &root.join("sub/nope.txt")), None);
    assert_eq!(file_rel_in_root(&root, &root), None);
    assert_eq!(
        file_rel_in_root(&root.join("missing"), &root.join("sub/a.txt")),
        None
    );
    assert_eq!(file_rel_in_root(&root, &root.join("../outside.txt")), None);
}

#[test]
fn resolve_paths_keeps_only_candidates_inside_a_room() {
    let (dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    let inside_abs = s(&room.join("sub/shot.png"));
    let outside_abs = s(&dir.path().join("outside.txt"));
    let got = resolve_paths_impl(
        &s(&room),
        &[
            "sub/shot.png".into(),
            inside_abs.clone(),
            outside_abs,
            "sub/missing.png".into(),
            "../outside.txt".into(),
            "sub/../../outside.txt".into(),
        ],
        &db,
    )
    .unwrap();
    assert_eq!(
        got,
        vec![
            Some(s(&room.join("sub/shot.png"))),
            Some(inside_abs),
            None,
            None,
            None,
            None
        ]
    );
}

#[test]
fn resolve_paths_nulls_candidates_past_the_cap_and_keeps_length() {
    let (_dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    let candidates: Vec<String> = (0..MAX_CANDIDATES + 3)
        .map(|_| "sub/shot.png".to_string())
        .collect();
    let got = resolve_paths_impl(&s(&room), &candidates, &db).unwrap();
    assert_eq!(got.len(), candidates.len());
    assert!(got[..MAX_CANDIDATES].iter().all(Option::is_some));
    assert!(got[MAX_CANDIDATES..].iter().all(Option::is_none));
}

#[test]
fn resolve_paths_refuses_a_cwd_outside_every_room() {
    let (dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    let err = resolve_paths_impl(&s(dir.path()), &["outside.txt".into()], &db).unwrap_err();
    assert!(err.contains("outside"), "unexpected error: {err}");
}

#[cfg(unix)]
#[test]
fn resolve_paths_nulls_a_symlink_escaping_the_room() {
    let (dir, room) = tree();
    std::os::unix::fs::symlink(dir.path().join("outside.txt"), room.join("link.txt")).unwrap();
    let (_d, db) = db_with_room_at(&room);
    let got = resolve_paths_impl(&s(&room), &["link.txt".into()], &db).unwrap();
    assert_eq!(got, vec![None]);
}

#[test]
fn path_in_room_checks_root_scope_and_returns_the_relative_path() {
    let (dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    assert_eq!(
        path_in_room_impl(&s(&room), &s(&room.join("sub/shot.png")), &db).unwrap(),
        Some("sub/shot.png".to_string())
    );
    assert_eq!(
        path_in_room_impl(&s(&room), &s(&dir.path().join("outside.txt")), &db).unwrap(),
        None
    );
    assert_eq!(
        path_in_room_impl(&s(&room), &s(&room.join("sub")), &db).unwrap(),
        None
    );
    let err = path_in_room_impl(&s(dir.path()), &s(&room.join("sub/shot.png")), &db).unwrap_err();
    assert!(err.contains("outside"), "unexpected error: {err}");
}

#[test]
fn out_of_room_absolute_candidates_are_null_whether_or_not_they_exist() {
    let (dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    let got = resolve_paths_impl(
        &s(&room),
        &[
            s(&dir.path().join("outside.txt")),
            s(&dir.path().join("no-such-file.txt")),
        ],
        &db,
    )
    .unwrap();
    assert_eq!(got, vec![None, None]);
}

#[test]
fn dotdot_out_of_the_room_is_null_and_inside_it_is_found() {
    let (_dir, room) = tree();
    std::fs::write(room.join("a.txt"), b"x").unwrap();
    std::fs::write(room.parent().unwrap().join("sibling.txt"), b"x").unwrap();
    let (_d, db) = db_with_room_at(&room);
    let got = resolve_paths_impl(
        &s(&room),
        &["../sibling.txt".into(), "sub/../a.txt".into()],
        &db,
    )
    .unwrap();
    assert_eq!(got, vec![None, Some(s(&room.join("sub/../a.txt")))]);
}

#[test]
fn unc_and_device_candidates_are_null() {
    let (_dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    let got = resolve_paths_impl(
        &s(&room),
        &[r"\\nohost.invalid\share\x".into(), r"\\.\pipe\x".into()],
        &db,
    )
    .unwrap();
    assert_eq!(got, vec![None, None]);
}

#[test]
fn lexical_gate_table() {
    let in_roots = |p: &str, roots: &[&str]| {
        let roots: Vec<PathBuf> = roots.iter().map(PathBuf::from).collect();
        lexically_in_roots(Path::new(p), &roots)
    };
    #[cfg(unix)]
    {
        assert!(in_roots("/srv/work/a/f", &["/srv/work/a"]));
        assert!(in_roots("/srv/work/a/./x/../f", &["/srv/work/a"]));
        assert!(!in_roots("/srv/work/ab", &["/srv/work/a"]));
        assert!(!in_roots("/srv/work/a/../b/f", &["/srv/work/a"]));
        assert!(!in_roots("/../srv/work/a/f", &["/srv/work/a"]));
        assert!(!in_roots("/srv/work/A/f", &["/srv/work/a"]));
        assert!(in_roots("/srv/work/a/f", &["/nope", "/srv/work/a"]));
        assert!(!in_roots("/srv/work/a/f", &[]));
    }
    #[cfg(windows)]
    {
        assert!(in_roots(r"C:\room\f", &[r"C:\room"]));
        assert!(in_roots(r"\\?\C:\room\f", &[r"C:\room"]));
        assert!(in_roots(r"C:\room\f", &[r"\\?\C:\room"]));
        assert!(in_roots(r"c:\ROOM\f", &[r"C:\room"]));
        assert!(in_roots(r"C:\room\.\x\..\f", &[r"C:\room"]));
        assert!(!in_roots(r"C:\room\..\other\f", &[r"C:\room"]));
        assert!(!in_roots(r"C:\roomy\f", &[r"C:\room"]));
        assert!(!in_roots(r"C:\..\room\f", &[r"C:\room"]));
        assert!(!in_roots(r"\\nohost.invalid\share\x", &[r"C:\room"]));
        assert!(!in_roots(r"\\.\pipe\x", &[r"C:\room"]));
        assert!(!in_roots(r"D:\room\f", &[r"C:\room"]));
        assert!(in_roots(r"\\srv\share\r\f", &[r"\\SRV\share\r"]));
    }
}

#[test]
fn tilde_with_home_outside_every_room_is_null() {
    let (dir, room) = tree();
    let (_d, db) = db_with_room_at(&room);
    let roots = Roots::from_cwds(&db.room_cwds().unwrap());
    // Home is the parent of the room: `~/outside.txt` exists but is outside.
    assert_eq!(
        roots.resolve(&room, Some(dir.path()), "~/outside.txt"),
        None
    );
    assert_eq!(
        roots.resolve(&room, Some(dir.path()), "~\\outside.txt"),
        None
    );
}

#[test]
fn a_directory_link_escaping_the_room_is_null() {
    let (dir, room) = tree();
    let outside_dir = dir.path().join("outdir");
    std::fs::create_dir_all(&outside_dir).unwrap();
    std::fs::write(outside_dir.join("f.txt"), b"x").unwrap();
    if !dir_link(&outside_dir, &room.join("lnk")) {
        eprintln!("skipped: cannot create a directory link here");
        return;
    }
    eprintln!("ran: directory link");
    let (_d, db) = db_with_room_at(&room);
    let got = resolve_paths_impl(&s(&room), &["lnk/f.txt".into(), "lnk".into()], &db).unwrap();
    assert_eq!(got, vec![None, None]);
}

#[test]
fn a_room_stored_under_a_non_canonical_spelling_still_resolves() {
    let (_dir, room) = tree();
    // `room/sub/..` is the same folder under a different spelling.
    let odd = room.join("sub").join("..");
    let (_d, db) = db_with_room_at(&odd);
    let got = resolve_paths_impl(&s(&odd), &["sub/shot.png".into()], &db).unwrap();
    assert_eq!(got, vec![Some(s(&odd.join("sub/shot.png")))]);
    // The canonical spelling of the same room is accepted too.
    let canon = std::fs::canonicalize(room.join("sub/shot.png")).unwrap();
    let got = resolve_paths_impl(&s(&odd), &[s(&canon)], &db).unwrap();
    assert_eq!(got, vec![Some(s(&canon))]);
}

#[test]
fn a_filesystem_root_room_contributes_no_roots_and_a_neighbour_still_resolves() {
    #[cfg(unix)]
    let fs_root = "/";
    #[cfg(windows)]
    let fs_root = r"C:\";
    #[cfg(windows)]
    let verbatim_root = r"\\?\C:\";
    let (_dir, room) = tree();
    let r = Roots::from_cwds(&[fs_root.to_string(), s(&room)]);
    assert_eq!(
        r.lexical.len(),
        2,
        "stored + canonical spelling of the room"
    );
    assert_eq!(r.canonical.len(), 1);
    assert!(!r.lexical.iter().any(|p| is_filesystem_root(p)));
    assert_eq!(
        r.resolve(&room, None, "sub/shot.png"),
        Some(room.join("sub/shot.png"))
    );
    // Alone, the root room puts nothing in scope, not even the room's file.
    let alone = Roots::from_cwds(&[fs_root.to_string()]);
    assert!(alone.lexical.is_empty() && alone.canonical.is_empty());
    assert_eq!(alone.resolve(&room, None, "sub/shot.png"), None);
    #[cfg(windows)]
    {
        let verbatim = Roots::from_cwds(&[verbatim_root.to_string()]);
        assert_eq!(verbatim.lexical.len(), 0);
    }
}

#[test]
fn filesystem_root_detection_table() {
    #[cfg(unix)]
    {
        assert!(is_filesystem_root(Path::new("/")));
        assert!(is_filesystem_root(Path::new("/a/..")));
        assert!(!is_filesystem_root(Path::new("/a")));
    }
    #[cfg(windows)]
    {
        assert!(is_filesystem_root(Path::new(r"C:\")));
        assert!(is_filesystem_root(Path::new(r"\\?\C:\")));
        assert!(is_filesystem_root(Path::new(r"\\srv\share\")));
        assert!(!is_filesystem_root(Path::new(r"C:\a")));
        assert!(!is_filesystem_root(Path::new(r"\\srv\share\a")));
    }
}

/// Windows trims the dot, so canonicalizing alone accepts the path: only the
/// link screen refuses it.
#[cfg(windows)]
#[test]
fn a_candidate_goes_through_the_link_screen() {
    let (_dir, room) = tree();
    let roots = roots(&[&room]);
    assert!(roots.resolve(&room, None, r"sub\shot.png").is_some());
    let dotted = room.join(r"sub.\shot.png");
    assert!(std::fs::canonicalize(&dotted).is_ok());
    assert_eq!(roots.resolve(&room, None, r"sub.\shot.png"), None);
}
