//! The Windows path shapes, on disk.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;

use super::family_tests::{env, group, remote};
use super::link_support::make_junction;
use super::{RemoteScope, resolve};
use crate::win_path::screen_links;
use crate::workspaces::scope::look_up;

struct Fixture {
    _tmp: TempDir,
    base: PathBuf,
    root: PathBuf,
    room: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = TempDir::new().unwrap();
    let base = dunce::canonicalize(tmp.path()).unwrap();
    let root = base.join("ws");
    let room_dir = base.join("room");
    for d in [&root, &room_dir] {
        fs::create_dir(d).unwrap();
    }
    Fixture {
        _tmp: tmp,
        base,
        root,
        room: room_dir,
    }
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

fn scope(f: &Fixture) -> RemoteScope {
    RemoteScope::new(Some(&f.root), &[s(&f.room)])
}

/// A file under `dir` whose path is over the 260 characters `dunce` writes
/// without a prefix.
fn long_file(dir: &Path) -> PathBuf {
    let mut deep = dir.to_path_buf();
    for c in ["a", "b", "c", "d", "e"] {
        deep.push(c.repeat(60));
    }
    fs::create_dir_all(&deep).unwrap();
    let file = deep.join("file.txt");
    fs::write(&file, "x").unwrap();
    assert!(file.as_os_str().len() > 260);
    assert!(s(&dunce::canonicalize(&file).unwrap()).starts_with(r"\\?\"));
    file
}

#[test]
fn a_path_over_260_characters_is_in_scope() {
    let f = fixture();
    let sc = scope(&f);
    let in_room = long_file(&f.room);
    sc.check_scoped(&s(&in_room)).unwrap();
    // A file about to be written beside it.
    sc.check_scoped(&s(&in_room.with_file_name("new.txt")))
        .unwrap();
    let under_ws = long_file(&f.root);
    sc.check_scoped(&s(&under_ws)).unwrap();
    sc.check_root(&s(&under_ws)).unwrap();
    assert_eq!(
        sc.check_root(&s(&in_room)).unwrap_err(),
        "outside_workspace_root"
    );
}

#[test]
fn device_like_names_are_in_scope() {
    let f = fixture();
    let sc = scope(&f);
    for dir in [&f.room, &f.root] {
        fs::write(dir.join("aux.rs"), "x").unwrap();
        fs::create_dir(dir.join("aux")).unwrap();
        fs::write(dir.join("aux").join("x.txt"), "x").unwrap();
    }
    for name in ["aux.rs", "aux", r"aux\x.txt", r"aux\new.txt"] {
        let p = format!(r"{}\{name}", s(&f.room));
        sc.check_scoped(&p)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let p = format!(r"{}\{name}", s(&f.root));
        sc.check_root(&p).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
}

#[test]
fn a_share_the_scope_is_not_on_is_refused_without_contacting_it() {
    let f = fixture();
    let sc = scope(&f);
    // A documentation address: nothing answers, and Windows takes about 21
    // seconds to give up, so a quick answer shows it never looked.
    for p in [
        r"\\192.0.2.1\share\x",
        r"\\?\UNC\192.0.2.1\share\x",
        "//192.0.2.1/share/x",
    ] {
        let start = Instant::now();
        assert_eq!(
            sc.check_scoped(p).unwrap_err(),
            "outside_remote_scope",
            "{p}"
        );
        assert_eq!(sc.check_root(p).unwrap_err(), "outside_remote_scope", "{p}");
        assert!(start.elapsed() < Duration::from_secs(2), "{p}");
    }
}

#[test]
fn a_verbatim_dot_dot_tail_cannot_step_out() {
    let f = fixture();
    let sc = scope(&f);
    fs::create_dir(f.room.join("in")).unwrap();
    fs::write(f.base.join("secret.txt"), "secret").unwrap();
    let tail = r"in\a/../../../secret.txt";
    // Without the prefix the text reaches the file outside the room.
    let plain = format!(r"{}\{tail}", s(&f.room));
    assert_eq!(fs::read_to_string(&plain).unwrap(), "secret");
    let verbatim = format!(r"\\?\{plain}");
    assert_eq!(
        sc.check_scoped(&verbatim).unwrap_err(),
        "outside_remote_scope"
    );
    assert_eq!(
        sc.check_root(&verbatim).unwrap_err(),
        "outside_remote_scope"
    );
}

#[test]
fn a_verbatim_spelling_of_a_file_in_a_room_is_in_scope() {
    let f = fixture();
    let sc = scope(&f);
    let file = f.room.join("a.txt");
    fs::write(&file, "x").unwrap();
    assert_eq!(
        sc.check_scoped(&format!(r"\\?\{}", s(&file))).unwrap(),
        file
    );
}

#[test]
fn a_device_spelling_of_a_file_in_a_room_is_refused() {
    let f = fixture();
    let sc = scope(&f);
    let file = f.room.join("a.txt");
    fs::write(&file, "x").unwrap();
    assert_eq!(
        sc.check_scoped(&format!(r"\\.\{}", s(&file))).unwrap_err(),
        "outside_remote_scope"
    );
}

/// The screen alone: the ssh session the Windows tests run in may not follow a
/// junction (os error 448), so canonicalizing is left out. A link to a share
/// has no test on disk: `mklink /J` takes local volumes only, and a symlink
/// needs a privilege the test account lacks. `win_path`'s tests cover it.
#[test]
fn a_junction_to_a_folder_in_the_room_passes_the_link_screen() {
    let f = fixture();
    let sc = scope(&f);
    let target = f.room.join("target");
    let link = f.room.join("link");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("a.txt"), "x").unwrap();
    assert!(make_junction(&target, &link), "mklink /J failed");
    let mut asked = Vec::new();
    screen_links(&s(&link.join("a.txt")), &sc.screen, |prefix| {
        asked.push(prefix.to_owned());
        look_up(prefix)
    })
    .unwrap();
    assert!(asked.contains(&s(&link)), "{asked:?}");
    assert_eq!(asked.last(), Some(&s(&target.join("a.txt"))), "{asked:?}");
}

/// Windows trims the dot, so canonicalizing alone accepts the path: only the
/// link screen refuses it. Fails if the scope stops calling the screen.
#[test]
fn check_scoped_runs_the_link_screen() {
    let f = fixture();
    let sc = scope(&f);
    fs::create_dir(f.room.join("in")).unwrap();
    fs::write(f.room.join("in").join("file.txt"), "x").unwrap();
    let dotted = format!(r"{}\in.\file.txt", s(&f.room));
    assert_eq!(
        resolve(&dotted).unwrap(),
        f.room.join("in").join("file.txt")
    );
    assert_eq!(sc.check_scoped(&dotted).unwrap_err(), "not_found");
}

/// Windows trims the dots, so canonicalizing alone accepts both spellings.
#[test]
fn a_final_name_of_only_dots_is_refused() {
    let f = fixture();
    let sc = scope(&f);
    fs::create_dir(f.room.join("in")).unwrap();
    fs::write(f.room.join("in").join("file.txt"), "x").unwrap();
    let dotted = format!(r"{}\in.\...", s(&f.room));
    resolve(&dotted).unwrap();
    assert_eq!(sc.check_scoped(&dotted).unwrap_err(), "not_found");
}

#[test]
fn a_file_named_with_a_trailing_dot_is_the_file_windows_reads() {
    let f = fixture();
    let sc = scope(&f);
    fs::create_dir(f.room.join("in")).unwrap();
    let file = f.room.join("in").join("file.txt");
    fs::write(&file, "x").unwrap();
    let dotted = format!(r"{}\in\file.txt.", s(&f.room));
    assert_eq!(sc.check_scoped(&dotted).unwrap(), file);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_browse_of_a_share_is_refused_without_contacting_it() {
    let e = env();
    for path in [r"\\192.0.2.1\share", r"\\?\UNC\192.0.2.1\share"] {
        let start = Instant::now();
        let r = remote(&e.d, group("workspaces", "browse", json!({"path": path}))).await;
        assert_eq!(r.unwrap_err(), "outside_remote_scope", "{path}");
        assert!(start.elapsed() < Duration::from_secs(2), "{path}");
    }
}
