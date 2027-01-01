use std::fs;
use std::path::Path;

use tempfile::TempDir;

use super::Workspaces;

/// A temp dir and the `Workspaces` rooted at it.
fn rig() -> (TempDir, Workspaces) {
    let dir = TempDir::new().unwrap();
    let ws = Workspaces::configure(dir.path()).unwrap();
    (dir, ws)
}

/// A main checkout: a real repository (git2), on `main` once it has a commit.
fn checkout(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    git2::Repository::init(dir).unwrap();
}

fn names(ws: &Workspaces) -> Vec<String> {
    ws.list().entries.into_iter().map(|e| e.name).collect()
}

#[test]
fn no_root_lists_nothing_and_refuses_browse() {
    let ws = Workspaces::none();
    let list = ws.list();
    assert_eq!(list.root, None);
    assert_eq!(list.entries.len(), 0);
    assert!(!list.truncated);
    assert_eq!(ws.browse("/").unwrap_err(), "no_workspace_root");
}

#[test]
fn configure_refuses_a_missing_folder_or_a_file() {
    let dir = TempDir::new().unwrap();
    assert!(Workspaces::configure(&dir.path().join("nope")).is_err());
    let file = dir.path().join("f");
    fs::write(&file, "x").unwrap();
    let err = Workspaces::configure(&file).unwrap_err();
    assert!(err.contains("not a directory"), "{err}");
}

#[test]
fn list_finds_checkouts_to_depth_three_and_not_four() {
    let (dir, ws) = rig();
    let r = dir.path();
    checkout(&r.join("d1"));
    checkout(&r.join("g/d2"));
    checkout(&r.join("g/h/d3"));
    checkout(&r.join("g/h/i/d4"));
    assert_eq!(names(&ws), ["d1", "d2", "d3"]);
}

#[test]
fn the_root_itself_counts_when_it_is_a_checkout_and_is_not_descended() {
    let (dir, ws) = rig();
    checkout(dir.path());
    checkout(&dir.path().join("inner"));
    let list = ws.list();
    assert_eq!(list.entries.len(), 1);
    assert_eq!(list.entries[0].path, list.root.unwrap());
}

#[test]
fn list_skips_worktrees_hidden_and_build_output_dirs() {
    let (dir, ws) = rig();
    let r = dir.path();
    checkout(&r.join("real"));
    // A worktree has a `.git` file.
    fs::create_dir_all(r.join("wt")).unwrap();
    fs::write(r.join("wt/.git"), "gitdir: /elsewhere").unwrap();
    for skipped in [".hidden", "node_modules", "target"] {
        checkout(&r.join(skipped).join("repo"));
    }
    checkout(&r.join("real/nested"));
    assert_eq!(names(&ws), ["real"]);
}

#[test]
fn list_reports_head_branch_and_sorts_by_path() {
    let (dir, ws) = rig();
    let r = dir.path();
    checkout(&r.join("b"));
    checkout(&r.join("a"));
    let repo = git2::Repository::open(r.join("a")).unwrap();
    let sig = git2::Signature::now("t", "t@example.com").unwrap();
    let tree = repo
        .find_tree(repo.index().unwrap().write_tree().unwrap())
        .unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
        .unwrap();
    let branch = Some(repo.head().unwrap().shorthand().unwrap().to_owned());
    let list = ws.list();
    assert_eq!(
        list.entries
            .iter()
            .map(|e| e.name.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert_eq!(list.entries[0].head_branch, branch);
    assert!(list.entries[0].head_branch.is_some());
    // Unborn HEAD reads as none.
    assert_eq!(list.entries[1].head_branch, None);
}

#[test]
fn list_stops_at_the_cap_and_says_so() {
    let (dir, ws) = rig();
    for n in ["a", "b", "c"] {
        checkout(&dir.path().join(n));
    }
    let list = ws.list_capped(2);
    assert_eq!(list.entries.len(), 2);
    assert!(list.truncated);
    let list = ws.list_capped(3);
    assert_eq!(list.entries.len(), 3);
    assert!(!list.truncated);
}

#[test]
fn browse_lists_visible_subdirectories_sorted() {
    let (dir, ws) = rig();
    let r = dir.path();
    for d in ["b", "a", ".hidden", "node_modules"] {
        fs::create_dir(r.join(d)).unwrap();
    }
    fs::write(r.join("file.txt"), "x").unwrap();
    let root = ws.root().unwrap().to_string_lossy().into_owned();
    let b = ws.browse(&root).unwrap();
    assert_eq!(b.path, root);
    let got: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(got, ["a", "b"]);
    assert!(Path::new(&b.entries[0].path).ends_with("a"));
    // And one level down.
    assert_eq!(ws.browse(&b.entries[0].path).unwrap().entries.len(), 0);
}

#[test]
fn browse_refuses_relative_missing_and_file_paths() {
    let (dir, ws) = rig();
    fs::write(dir.path().join("f"), "x").unwrap();
    assert_eq!(ws.browse("a/b").unwrap_err(), "not_absolute");
    let missing = ws.root().unwrap().join("missing");
    assert_eq!(
        ws.browse(&missing.to_string_lossy()).unwrap_err(),
        "not_found"
    );
    let file = ws.root().unwrap().join("f");
    assert_eq!(
        ws.browse(&file.to_string_lossy()).unwrap_err(),
        "not_a_directory"
    );
}

#[test]
fn browse_refuses_a_dotdot_escape() {
    let (dir, ws) = rig();
    let root = ws.root().unwrap();
    fs::create_dir_all(root.join("a")).unwrap();
    // `<root>/a/../..` is the root's parent, which exists.
    let escape = root.join("a").join("..").join("..");
    assert!(dir.path().parent().unwrap().exists());
    assert_eq!(
        ws.browse(&escape.to_string_lossy()).unwrap_err(),
        "outside_workspace_root"
    );
    // A `..` that stays inside is fine and answers the canonical path.
    let inside = root.join("a").join("..");
    assert_eq!(
        ws.browse(&inside.to_string_lossy()).unwrap().path,
        root.to_string_lossy()
    );
}

#[test]
fn browse_refuses_a_sibling_that_shares_the_roots_string_prefix() {
    let parent = TempDir::new().unwrap();
    let root = parent.path().join("ws");
    let evil = parent.path().join("ws-evil");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&evil).unwrap();
    let ws = Workspaces::configure(&root).unwrap();
    let evil = dunce::canonicalize(evil).unwrap();
    assert_eq!(
        ws.browse(&evil.to_string_lossy()).unwrap_err(),
        "outside_workspace_root"
    );
}

/// Makes a directory link. Unix: a symlink, which must succeed. Windows: a
/// symlink, else a junction (`mklink /J`, no privilege needed); `false` only
/// when both fail, in which case the caller skips the case.
fn symlink_dir(target: &Path, link: &Path) -> bool {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).expect("symlink");
        eprintln!("link method: symlink");
        true
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target, link).is_ok() {
            eprintln!("link method: symlink");
            return true;
        }
        let ok = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            eprintln!("link method: junction");
        }
        ok
    }
}

#[test]
fn browse_omits_a_symlink_to_outside_and_refuses_to_enter_it() {
    let parent = TempDir::new().unwrap();
    let root = parent.path().join("ws");
    let outside = parent.path().join("outside");
    fs::create_dir_all(root.join("inside")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let ws = Workspaces::configure(&root).unwrap();
    let canon_root = ws.root().unwrap();
    if !symlink_dir(&outside, &canon_root.join("link-out"))
        || !symlink_dir(&canon_root.join("inside"), &canon_root.join("link-in"))
    {
        eprintln!("skipped: cannot create a directory symlink here");
        return;
    }
    let b = ws.browse(&canon_root.to_string_lossy()).unwrap();
    let got: Vec<_> = b.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(got, ["inside", "link-in"]);
    assert_eq!(
        ws.browse(&canon_root.join("link-out").to_string_lossy())
            .unwrap_err(),
        "outside_workspace_root"
    );
}

#[test]
fn list_does_not_follow_a_symlinked_directory() {
    let parent = TempDir::new().unwrap();
    let root = parent.path().join("ws");
    let outside = parent.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    checkout(&outside.join("repo"));
    let ws = Workspaces::configure(&root).unwrap();
    if !symlink_dir(&outside, &ws.root().unwrap().join("link")) {
        eprintln!("skipped: cannot create a directory symlink here");
        return;
    }
    assert_eq!(ws.list().entries.len(), 0);
}

#[test]
fn a_clone_follows_an_installed_root() {
    let (_first, ws) = rig();
    let clone = ws.clone();
    let second = TempDir::new().unwrap();
    checkout(&second.path().join("repo"));
    let root = dunce::canonicalize(second.path()).unwrap();
    ws.install_canonical(Some(root.clone()));
    assert_eq!(clone.root(), Some(root));
    assert_eq!(names(&clone), ["repo"]);

    ws.install_canonical(None);
    assert_eq!(clone.root(), None);
    assert_eq!(clone.list().root, None);
}

/// `dunce` keeps the `\\?\` prefix for a name like a DOS device, under a root
/// that has none.
#[cfg(windows)]
#[test]
fn browse_enters_a_folder_named_like_a_device() {
    let (dir, ws) = rig();
    fs::create_dir_all(dir.path().join("aux").join("sub")).unwrap();
    let root = ws.root().unwrap().to_string_lossy().into_owned();
    let top = ws.browse(&root).unwrap();
    let aux = ws.browse(&top.entries[0].path).unwrap();
    assert_eq!(aux.entries[0].name, "sub");
    assert_eq!(ws.browse(&aux.entries[0].path).unwrap().entries.len(), 0);
}
