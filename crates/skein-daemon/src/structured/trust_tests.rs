use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tempfile::TempDir;

use super::{
    FolderTrust, candidate_folders, decide, folder_trust, is_unc_or_device, path_key,
    session_folder_trust, session_home, too_wide_to_trust,
};

/// A temp dir in its resolved spelling, so keys built from it match.
struct Fixture {
    _tmp: TempDir,
    root: PathBuf,
    home: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = dunce::canonicalize(tmp.path()).unwrap();
        let home = root.join("home");
        fs::create_dir(&home).unwrap();
        Self {
            _tmp: tmp,
            root,
            home,
        }
    }

    fn dir(&self, rel: &str) -> PathBuf {
        let dir = self.root.join(rel);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn trust(&self, folders: &[&Path]) {
        write(&self.home.join(".claude.json"), &trusting(folders));
    }

    fn verdict(&self, cwd: &Path) -> FolderTrust {
        folder_trust(cwd, &self.home, None)
    }
}

fn trusting(folders: &[&Path]) -> String {
    let projects: serde_json::Map<String, Value> = folders
        .iter()
        .map(|f| {
            (
                f.to_str().unwrap().to_owned(),
                json!({ "hasTrustDialogAccepted": true, "other": [1] }),
            )
        })
        .collect();
    json!({ "projects": projects, "numStartups": 3 }).to_string()
}

fn write(file: &Path, text: &str) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// A repository at `dir` with one commit.
fn repo_at(dir: &Path) -> git2::Repository {
    let repo = git2::Repository::init(dir).unwrap();
    {
        let sig = git2::Signature::now("t", "t@example.invalid").unwrap();
        let tree = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
    }
    repo
}

fn env_of(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
    pairs
        .iter()
        .map(|(k, v)| (OsString::from(k), OsString::from(v)))
        .collect()
}

#[test]
fn the_session_environment_names_the_home_directory() {
    #[cfg(windows)]
    let cases: &[(&[(&str, &str)], &str)] = &[
        (&[("USERPROFILE", "/other")], "/other"),
        (&[("UserProfile", "/other")], "/other"),
        (&[("USERPROFILE", "")], "/daemon"),
        (&[("HOME", "/other")], "/daemon"),
        (&[], "/daemon"),
    ];
    #[cfg(not(windows))]
    let cases: &[(&[(&str, &str)], &str)] = &[
        (&[("HOME", "/other")], "/other"),
        (&[("Home", "/other")], "/daemon"),
        (&[("HOME", "")], "/daemon"),
        (&[("USERPROFILE", "/other")], "/daemon"),
        (&[], "/daemon"),
    ];
    for (pairs, want) in cases {
        let home = session_home(&env_of(pairs), Some(PathBuf::from("/daemon")));
        assert_eq!(home, Some(PathBuf::from(want)), "{pairs:?}");
    }
    assert_eq!(session_home(&[], None), None);
}

#[test]
fn the_session_record_is_read_from_its_home_unless_a_config_dir_is_set() {
    let fx = Fixture::new();
    let cwd = fx.dir("w");
    let config = fx.dir("config");
    fx.trust(&[&cwd]);
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let mut env = env_of(&[(home_var, fx.home.to_str().unwrap())]);
    assert_eq!(session_folder_trust(&cwd, &env), FolderTrust::Trusted);

    env.push(("CLAUDE_CONFIG_DIR".into(), config.into_os_string()));
    assert_eq!(session_folder_trust(&cwd, &env), FolderTrust::Untrusted);
}

#[test]
fn keys_ignore_slash_direction_and_a_trailing_slash() {
    for (a, b) in [
        ("/x/y", "/x/y/"),
        ("/x/y", "\\x\\y"),
        ("C:/x", "C:\\x\\"),
        ("C:/", "C:\\"),
        ("C:/x", "\\\\?\\C:\\x"),
    ] {
        assert_eq!(path_key(Path::new(a)), path_key(Path::new(b)), "{a} {b}");
    }
    assert_eq!(path_key(Path::new("/")), "/");
    assert!(path_key(Path::new("C:\\")).ends_with(":/"));
}

#[cfg(windows)]
#[test]
fn keys_ignore_case_on_windows() {
    assert_eq!(
        path_key(Path::new("c:/Work/Repo")),
        path_key(Path::new("C:\\work\\repo"))
    );
}

#[cfg(windows)]
#[test]
fn case_folding_never_merges_names_ntfs_keeps_apart() {
    let verdict = |cwd: &str, key: &str| {
        let config = json!({ "projects": { key: { "hasTrustDialogAccepted": true } } });
        decide(&[PathBuf::from(cwd)], &[Ok(config)])
    };
    for (a, b) in [("C:/Work", "c:/work"), ("C:/\u{C5}ngra", "c:/\u{E5}ngra")] {
        assert_eq!(verdict(a, b), FolderTrust::Trusted, "{a} {b}");
        assert_eq!(verdict(b, a), FolderTrust::Trusted, "{b} {a}");
    }
    // Kelvin, Angstrom and Ohm signs against the letters they lower-case to.
    for (sign, letters) in [
        ("\u{212A}", ["k", "K"]),
        ("\u{212B}", ["\u{E5}", "\u{C5}"]),
        ("\u{2126}", ["\u{3C9}", "\u{3A9}"]),
    ] {
        for letter in letters {
            let odd = format!("C:/wor{sign}");
            let plain = format!("C:/wor{letter}");
            assert_eq!(
                verdict(&odd, &plain),
                FolderTrust::Untrusted,
                "{odd} {plain}"
            );
            assert_eq!(
                verdict(&plain, &odd),
                FolderTrust::Untrusted,
                "{plain} {odd}"
            );
        }
    }
}

#[cfg(not(windows))]
#[test]
fn keys_are_case_sensitive_off_windows() {
    assert_ne!(
        path_key(Path::new("/Work/Repo")),
        path_key(Path::new("/work/repo"))
    );
}

#[test]
fn only_a_boolean_true_is_trust() {
    let candidates = [PathBuf::from("/w")];
    for (entry, trusted) in [
        (json!({ "hasTrustDialogAccepted": true }), true),
        (json!({ "hasTrustDialogAccepted": false }), false),
        (json!({}), false),
        (json!({ "hasTrustDialogAccepted": "true" }), false),
        (json!({ "hasTrustDialogAccepted": 1 }), false),
        (json!(true), false),
    ] {
        let config = json!({ "projects": { "/w": entry } });
        let want = if trusted {
            FolderTrust::Trusted
        } else {
            FolderTrust::Untrusted
        };
        assert_eq!(decide(&candidates, &[Ok(config.clone())]), want, "{config}");
    }
    for config in [json!({}), json!({ "projects": [] }), json!([])] {
        assert_eq!(decide(&candidates, &[Ok(config)]), FolderTrust::Untrusted);
    }
}

#[test]
fn candidates_stop_at_the_git_root_and_add_the_main_checkout() {
    let cwd = Path::new("/a/repo/sub");
    let paths = |list: &[&str]| list.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(
        candidate_folders(cwd, Some(Path::new("/a/repo")), None),
        paths(&["/a/repo/sub", "/a/repo"])
    );
    assert_eq!(
        candidate_folders(cwd, Some(Path::new("/a/repo")), Some(Path::new("/m"))),
        paths(&["/a/repo/sub", "/a/repo", "/m"])
    );
    assert_eq!(
        candidate_folders(cwd, None, None),
        paths(&["/a/repo/sub", "/a/repo", "/a", "/"])
    );
}

#[test]
fn a_repo_is_covered_by_its_root_but_nothing_above_it() {
    let fx = Fixture::new();
    let repo = fx.dir("parent/repo");
    repo_at(&repo);
    let sub = fx.dir("parent/repo/a/b");
    let filesystem_root = fx.root.ancestors().last().unwrap().to_path_buf();

    fx.trust(&[&repo]);
    assert_eq!(fx.verdict(&repo), FolderTrust::Trusted);
    assert_eq!(fx.verdict(&sub), FolderTrust::Trusted);

    for above in [fx.root.join("parent"), filesystem_root] {
        fx.trust(&[&above]);
        assert_eq!(fx.verdict(&sub), FolderTrust::Untrusted, "{above:?}");
    }
}

#[test]
fn a_git_entry_libgit2_cannot_open_still_ends_the_walk() {
    let fx = Fixture::new();
    let inner = fx.dir("outer/inner");
    fx.dir("outer/inner/.git");

    fx.trust(&[&fx.root.join("outer")]);
    assert_eq!(fx.verdict(&inner), FolderTrust::Untrusted);
    fx.trust(&[&inner]);
    assert_eq!(fx.verdict(&inner), FolderTrust::Trusted);
}

#[test]
fn a_linked_worktree_is_covered_by_the_main_checkout() {
    let fx = Fixture::new();
    let main = fx.dir("main");
    let repo = repo_at(&main);
    fx.dir("trees");
    let tree = fx.root.join("trees/wt");
    repo.worktree("wt", &tree, None).unwrap();
    let sub = fx.dir("trees/wt/sub");

    fx.trust(&[&main]);
    assert_eq!(fx.verdict(&tree), FolderTrust::Trusted);
    assert_eq!(fx.verdict(&sub), FolderTrust::Trusted);

    // Above the worktree's own root is still above the repository.
    fx.trust(&[&fx.root.join("trees")]);
    assert_eq!(fx.verdict(&sub), FolderTrust::Untrusted);
}

#[test]
fn a_linked_worktree_inside_the_main_checkout_is_covered_by_it() {
    let fx = Fixture::new();
    let main = fx.dir("main");
    let repo = repo_at(&main);
    fx.dir("main/.worktrees");
    let tree = main.join(".worktrees/foo");
    repo.worktree("foo", &tree, None).unwrap();

    fx.trust(&[&main]);
    assert_eq!(fx.verdict(&tree), FolderTrust::Trusted);
}

#[test]
fn an_over_long_or_irregular_git_file_is_not_a_linked_worktree() {
    let fx = Fixture::new();
    let main = fx.dir("main");
    let repo = repo_at(&main);
    let tree = fx.root.join("wt");
    repo.worktree("wt", &tree, None).unwrap();
    fx.trust(&[&main]);
    let commondir = main.join(".git/worktrees/wt/commondir");

    // Padded with line endings, which the reader would otherwise strip.
    for file in [tree.join(".git"), commondir.clone()] {
        let original = fs::read_to_string(&file).unwrap();
        assert_eq!(fx.verdict(&tree), FolderTrust::Trusted);
        write(&file, &format!("{original}{}", "\n".repeat(5000)));
        assert_eq!(fx.verdict(&tree), FolderTrust::Untrusted, "{file:?}");
        write(&file, &original);
    }

    fs::remove_file(&commondir).unwrap();
    fs::create_dir(&commondir).unwrap();
    assert_eq!(fx.verdict(&tree), FolderTrust::Untrusted);
}

#[test]
fn a_config_that_is_not_a_regular_file_is_unreadable() {
    let fx = Fixture::new();
    let cwd = fx.dir("w");
    fx.dir("home/.claude.json");

    let FolderTrust::Unreadable(reason) = fx.verdict(&cwd) else {
        panic!("expected unreadable");
    };
    assert!(reason.contains("not a regular file"), "{reason}");
}

/// What makes libgit2 take `admin` for a linked worktree of the repository
/// whose git directory is `common`.
fn forge_admin(admin: &Path, dot_git: &Path, common: &Path) {
    write(&admin.join("HEAD"), "ref: refs/heads/main\n");
    write(&admin.join("gitdir"), &format!("{}\n", dot_git.display()));
    write(&admin.join("commondir"), &format!("{}\n", common.display()));
}

#[test]
fn a_forged_git_file_does_not_borrow_another_repos_trust() {
    let fx = Fixture::new();
    let trusted = fx.dir("trusted");
    repo_at(&trusted);
    let evil = fx.dir("evil");
    write(&evil.join(".git"), "gitdir: ./x\n");
    forge_admin(&evil.join("x"), &evil.join(".git"), &trusted.join(".git"));

    fx.trust(&[&trusted]);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
}

#[test]
fn a_forged_git_directory_does_not_borrow_another_repos_trust() {
    let fx = Fixture::new();
    let trusted = fx.dir("trusted");
    repo_at(&trusted);
    let evil = fx.dir("evil");
    let dot_git = evil.join(".git");
    forge_admin(&dot_git, &dot_git, &trusted.join(".git"));

    fx.trust(&[&trusted]);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
}

/// The two files that make a git directory, as far as the check looks.
fn pose_as_git_dir(dir: &Path) {
    write(&dir.join("HEAD"), "ref: refs/heads/main\n");
    fs::create_dir_all(dir.join("objects")).unwrap();
}

#[test]
fn a_folder_playing_its_own_admin_dir_does_not_borrow_a_parents_trust() {
    let fx = Fixture::new();
    let parent = fx.dir("x");
    let evil = fx.dir("x/worktrees/evil");
    write(&evil.join(".git"), "gitdir: .\n");
    write(&evil.join("commondir"), "../..\n");
    write(&evil.join("gitdir"), ".git\n");

    fx.trust(&[&parent]);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
    // Even if the parent passes for a git directory.
    pose_as_git_dir(&parent);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
}

#[test]
fn an_admin_dir_inside_the_folder_does_not_borrow_a_parents_trust() {
    let fx = Fixture::new();
    let parent = fx.dir("x");
    let evil = fx.dir("x/worktrees");
    write(&evil.join(".git"), "gitdir: a\n");
    write(&evil.join("a/commondir"), "../..\n");
    write(&evil.join("a/gitdir"), "../.git\n");

    fx.trust(&[&parent]);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
    pose_as_git_dir(&parent);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
}

#[test]
fn a_common_dir_that_is_not_a_git_directory_vouches_for_nothing() {
    let fx = Fixture::new();
    let parent = fx.dir("x");
    let tree = fx.dir("tree");
    write(&tree.join(".git"), "gitdir: ../x/worktrees/a\n");
    write(&parent.join("worktrees/a/commondir"), "../..\n");
    forge_back_pointer(&parent.join("worktrees/a"), &tree);

    fx.trust(&[&parent]);
    assert_eq!(fx.verdict(&tree), FolderTrust::Untrusted);
    pose_as_git_dir(&parent);
    assert_eq!(fx.verdict(&tree), FolderTrust::Trusted);
}

fn forge_back_pointer(admin: &Path, tree: &Path) {
    let dot_git = tree.join(".git");
    write(&admin.join("gitdir"), &format!("{}\n", dot_git.display()));
}

#[cfg(windows)]
#[test]
fn unc_and_device_paths_are_refused_before_any_lookup() {
    for (path, refused) in [
        (r"\\host\share\x", true),
        ("//host/share/x", true),
        (r"\/host\share", true),
        (r"\\?\C:\x", true),
        (r"\\?\UNC\host\share", true),
        (r"\\.\pipe\x", true),
        ("//./C:/x", true),
        (r"\??\UNC\host\share", true),
        (r"C:\x", false),
        ("C:/x/.git", false),
        (r"\x", false),
        ("../..", false),
        (".", false),
    ] {
        assert_eq!(is_unc_or_device(path), refused, "{path}");
    }
}

#[cfg(not(windows))]
#[test]
fn no_path_is_unc_off_windows() {
    for path in ["//host/share/x", r"\\host\share", "/x", ".."] {
        assert!(!is_unc_or_device(path), "{path}");
    }
}

#[test]
fn a_worktree_the_main_checkout_lists_elsewhere_is_not_covered() {
    let fx = Fixture::new();
    let main = fx.dir("main");
    let repo = repo_at(&main);
    let tree = fx.root.join("wt");
    repo.worktree("wt", &tree, None).unwrap();
    // A copy of the worktree's `.git` file, not the one the entry names.
    let copy = fx.dir("copy");
    fs::copy(tree.join(".git"), copy.join(".git")).unwrap();

    fx.trust(&[&main]);
    assert_eq!(fx.verdict(&copy), FolderTrust::Untrusted);
    assert_eq!(fx.verdict(&tree), FolderTrust::Trusted);

    write(
        &main.join(".git/worktrees/wt/gitdir"),
        &format!("{}\n", copy.join(".git").display()),
    );
    assert_eq!(fx.verdict(&tree), FolderTrust::Untrusted);
}

#[cfg(unix)]
#[test]
fn a_linked_git_file_does_not_borrow_a_worktrees_trust() {
    let fx = Fixture::new();
    let main = fx.dir("main");
    let repo = repo_at(&main);
    let tree = fx.root.join("wt");
    repo.worktree("wt", &tree, None).unwrap();
    let evil = fx.dir("evil");
    std::os::unix::fs::symlink(tree.join(".git"), evil.join(".git")).unwrap();

    fx.trust(&[&main]);
    assert_eq!(fx.verdict(&evil), FolderTrust::Untrusted);
}

#[test]
fn a_worktree_of_a_bare_repo_is_covered_by_the_bare_repo() {
    let fx = Fixture::new();
    let bare = fx.dir("bare.git");
    let repo = git2::Repository::init_bare(&bare).unwrap();
    {
        let sig = git2::Signature::now("t", "t@example.invalid").unwrap();
        let tree = repo.treebuilder(None).unwrap().write().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
    }
    let tree = fx.root.join("wt");
    repo.worktree("wt", &tree, None).unwrap();

    assert_eq!(fx.verdict(&tree), FolderTrust::Untrusted);
    fx.trust(&[&bare]);
    assert_eq!(fx.verdict(&tree), FolderTrust::Trusted);
}

#[test]
fn a_folder_that_cannot_be_resolved_still_stops_at_its_repo_root() {
    let fx = Fixture::new();
    let repo = fx.dir("parent/repo");
    repo_at(&repo);
    let gone = repo.join("gone/sub");

    fx.trust(&[&fx.root.join("parent")]);
    assert_eq!(fx.verdict(&gone), FolderTrust::Untrusted);
    fx.trust(&[&repo]);
    assert_eq!(fx.verdict(&gone), FolderTrust::Trusted);
}

#[cfg(unix)]
#[test]
fn a_link_outside_a_repo_is_not_covered_by_the_links_parents() {
    let fx = Fixture::new();
    let target = fx.dir("elsewhere/plain");
    let link = fx.dir("links").join("l");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    fx.trust(&[&fx.root.join("links")]);
    assert_eq!(fx.verdict(&link), FolderTrust::Untrusted);
    for covering in [link.clone(), fx.root.join("elsewhere")] {
        fx.trust(&[&covering]);
        assert_eq!(fx.verdict(&link), FolderTrust::Trusted, "{covering:?}");
    }
}

#[test]
fn outside_a_repo_an_ancestor_covers_and_a_child_does_not() {
    let fx = Fixture::new();
    let parent = fx.dir("plain");
    let child = fx.dir("plain/child");

    fx.trust(&[&parent]);
    assert_eq!(fx.verdict(&child), FolderTrust::Trusted);
    fx.trust(&[&child]);
    assert_eq!(fx.verdict(&parent), FolderTrust::Untrusted);
}

#[cfg(unix)]
#[test]
fn a_link_into_a_repo_is_not_covered_by_the_links_parents() {
    let fx = Fixture::new();
    repo_at(&fx.dir("repo"));
    let target = fx.dir("repo/sub");
    let link = fx.dir("links").join("l");
    std::os::unix::fs::symlink(&target, &link).unwrap();

    fx.trust(&[&fx.root.join("links")]);
    assert_eq!(fx.verdict(&link), FolderTrust::Untrusted);
    fx.trust(&[&link]);
    assert_eq!(fx.verdict(&link), FolderTrust::Trusted);
}

#[test]
fn a_set_config_dir_replaces_the_home_files() {
    let fx = Fixture::new();
    let cwd = fx.dir("w");
    let config = fx.dir("config");
    fx.trust(&[&cwd]);
    write(&fx.home.join(".claude/.config.json"), &trusting(&[&cwd]));

    let verdict = || folder_trust(&cwd, &fx.home, Some(&config));
    assert_eq!(verdict(), FolderTrust::Untrusted);
    for name in [".claude.json", ".config.json"] {
        write(&config.join(name), &trusting(&[&cwd]));
        assert_eq!(verdict(), FolderTrust::Trusted, "{name}");
        fs::remove_file(config.join(name)).unwrap();
    }
}

#[test]
fn the_dot_config_file_alone_counts() {
    let fx = Fixture::new();
    let cwd = fx.dir("w");
    assert_eq!(fx.verdict(&cwd), FolderTrust::Untrusted);
    write(&fx.home.join(".claude/.config.json"), &trusting(&[&cwd]));
    assert_eq!(fx.verdict(&cwd), FolderTrust::Trusted);
}

#[test]
fn a_refusal_points_to_the_pane() {
    assert_eq!(FolderTrust::Trusted.refusal(), None);
    let (kind, message) = FolderTrust::Untrusted.refusal().unwrap();
    assert_eq!(kind, "untrusted");
    assert!(message.contains("in this pane"), "{message}");
    assert!(message.contains("terminal view"), "{message}");
    let (kind, message) = FolderTrust::Unreadable("why".to_owned()).refusal().unwrap();
    assert_eq!(kind, "unreadable");
    assert!(message.contains("(why)"), "{message}");
    assert!(message.contains("from this pane"), "{message}");
}

#[test]
fn broken_json_is_unreadable_unless_another_file_says_trusted() {
    let fx = Fixture::new();
    let cwd = fx.dir("w");
    write(&fx.home.join(".claude.json"), "{ \"secret\": hunter2");

    let FolderTrust::Unreadable(reason) = fx.verdict(&cwd) else {
        panic!("expected unreadable");
    };
    assert!(reason.contains(".claude.json"), "{reason}");
    assert!(!reason.contains("hunter2"), "{reason}");

    write(&fx.home.join(".claude/.config.json"), &trusting(&[&cwd]));
    assert_eq!(fx.verdict(&cwd), FolderTrust::Trusted);
}

#[test]
fn a_root_the_home_and_anything_above_it_are_too_wide_to_trust() {
    let fx = Fixture::new();
    let below = fx.dir("home/project");
    let beside = fx.dir("elsewhere");
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let env = env_of(&[(home_var, fx.home.to_str().unwrap())]);
    let filesystem_root = fx.root.ancestors().last().unwrap().to_path_buf();

    for wide in [&filesystem_root, &fx.root, &fx.home] {
        assert!(too_wide_to_trust(wide, &env, None), "{wide:?}");
    }
    for narrow in [&below, &beside] {
        assert!(!too_wide_to_trust(narrow, &env, None), "{narrow:?}");
    }
    // A root is too wide whatever the home is.
    let elsewhere = env_of(&[(home_var, "/no/such/home")]);
    assert!(too_wide_to_trust(&filesystem_root, &elsewhere, None));
}

#[test]
fn the_daemon_users_home_is_too_wide_whatever_home_the_session_names() {
    let fx = Fixture::new();
    let real = fx.dir("users/me");
    let below = fx.dir("users/me/project");
    let home_var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let env = env_of(&[(home_var, fx.home.to_str().unwrap())]);

    for wide in [&real, &fx.root.join("users")] {
        assert!(!too_wide_to_trust(wide, &env, None), "{wide:?}");
        assert!(too_wide_to_trust(wide, &env, Some(&real)), "{wide:?}");
    }
    assert!(!too_wide_to_trust(&below, &env, Some(&real)));
    // With no home named by the session, the real one still counts.
    assert!(too_wide_to_trust(&real, &[], Some(&real)));
}

/// A link to nothing: a junction on Windows when symlinks need a privilege.
/// `false` when neither can be made.
fn dangling_link(link: &Path) -> bool {
    let target = link.with_file_name("no-such-target");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link).is_ok()
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_dir(&target, link).is_ok()
            || std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                .arg(link)
                .arg(&target)
                .output()
                .is_ok_and(|out| out.status.success())
    }
}

#[test]
fn a_linked_git_entry_ends_the_walk_without_being_followed() {
    let fx = Fixture::new();
    let inner = fx.dir("outer/inner");
    if !dangling_link(&inner.join(".git")) {
        eprintln!("skipped: cannot create a link here");
        return;
    }

    fx.trust(&[&fx.root.join("outer")]);
    assert_eq!(fx.verdict(&inner), FolderTrust::Untrusted);
    fx.trust(&[&inner]);
    assert_eq!(fx.verdict(&inner), FolderTrust::Trusted);
}
