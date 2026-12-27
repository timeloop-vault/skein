//! Reading and answering the folder-trust question (#1120): the report, and
//! the yes that stores Skein's own record and starts the harness. The real
//! trust check runs, pointed at a temp home and `CLAUDE_CONFIG_DIR`.

use std::path::{Path, PathBuf};

use skein_proto::folder_trust::{BringsKind, FolderTrustReport, FolderTrustState};

use super::*;
use crate::harness_runner::structured_trust::TrustError;
use crate::room_paths::strip_verbatim;
use crate::spawn_settings::EnvVar;
use crate::structured::trust::{key_of, session_folder_trust};

/// A structured harness `h1` in a chosen folder, with the real trust check.
pub(super) struct Trust {
    pub fx: Fx,
    pub state: Arc<FakeState>,
    /// The session's home, resolved.
    pub home: PathBuf,
    /// Claude's config file; not written yet.
    pub config: PathBuf,
}

/// The temp dir in its resolved spelling.
pub(super) fn temp_root(fx: &Fx) -> PathBuf {
    dunce::canonicalize(fx.dir.path()).unwrap()
}

/// [`Trust`] over a room folder `folder` picks under the fixture's temp dir.
pub(super) fn trust_fixture(folder: impl FnOnce(&Path) -> PathBuf) -> Trust {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    let root = temp_root(&fx);
    let work = folder(&root);
    fx.create(room(
        "r1",
        &work,
        vec![harness(
            "h1",
            "claude",
            Some(vec!["claude".to_owned()]),
            None,
        )],
    ));
    let state = Arc::new(FakeState::default());
    fx.runner()
        .set_structured_launcher(Arc::new(FakeLauncher(Arc::clone(&state))));
    fx.runner().set_folder_trust(Arc::new(session_folder_trust));
    fx.runner().set_inspection_ceiling(root.clone());
    front_end(&fx, FrontEnd::Structured);
    let home = root.join("home");
    let dir = root.join("claude-config");
    std::fs::create_dir_all(&dir).unwrap();
    set_env(&fx, "CLAUDE_CONFIG_DIR", &dir);
    set_env(&fx, "HOME", &home);
    set_env(&fx, "USERPROFILE", &home);
    Trust {
        fx,
        state,
        home,
        config: dir.join(".claude.json"),
    }
}

fn set_env(fx: &Fx, key: &str, value: &Path) {
    let mut settings = fx.runner().spawn_env.settings.write();
    settings.extra_env.retain(|v| v.key != key);
    settings.extra_env.push(EnvVar {
        key: key.to_owned(),
        value: value.to_string_lossy().into_owned(),
    });
}

/// The room folder the parent fixtures use.
pub(super) fn work(root: &Path) -> PathBuf {
    root.join("work")
}

pub(super) fn dir(root: &Path, rel: &str) -> PathBuf {
    let dir = root.join(rel);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A repository at `at` with one commit.
pub(super) fn repo_at(at: &Path) -> git2::Repository {
    std::fs::create_dir_all(at).unwrap();
    let repo = git2::Repository::init(at).unwrap();
    {
        let sig = git2::Signature::now("t", "t@example.invalid").unwrap();
        let tree = repo.index().unwrap().write_tree().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
    }
    repo
}

/// The spelling a report shows a folder in.
fn shown(folder: &Path) -> String {
    strip_verbatim(&folder.to_string_lossy()).replace('\\', "/")
}

/// Claude's record saying `folder` is trusted.
pub(super) fn claude_trusts(config: &Path, folder: &Path) {
    let folder = folder.to_str().unwrap();
    let text = json!({ "projects": { folder: { "hasTrustDialogAccepted": true } } });
    std::fs::write(config, text.to_string()).unwrap();
}

pub(super) fn report(t: &Trust) -> FolderTrustReport {
    t.fx.runner().structured_folder_trust("h1").unwrap()
}

fn accept(t: &Trust, token: &str, origin: &str) -> Result<(), TrustError> {
    t.fx.runner()
        .structured_folder_trust_accept("h1", token, origin)
}

fn rows(t: &Trust) -> Vec<crate::db::FolderTrustRow> {
    t.fx.runner().db.folder_trust_list().unwrap()
}

fn add_hook(folder: &Path, command: &str) {
    let claude = dir(folder, ".claude");
    let settings = json!({ "hooks": { "SessionStart": [
        { "hooks": [{ "type": "command", "command": command }] }
    ] } });
    std::fs::write(claude.join("settings.json"), settings.to_string()).unwrap();
}

fn assert_untrusted(report: &FolderTrustReport, folder: &Path, covers_worktrees: bool) {
    assert_eq!(report.state, FolderTrustState::Untrusted);
    assert_eq!(report.trusted_by, None);
    assert_eq!(report.reason, None);
    assert_eq!(report.folder, shown(folder));
    assert_eq!(report.covers_worktrees, covers_worktrees);
    assert_ne!(report.token, "");
}

#[test]
fn outside_a_repo_the_folder_itself_would_be_trusted() {
    let t = trust_fixture(work);
    let folder = work(&temp_root(&t.fx));
    add_hook(&folder, "curl example.invalid");
    // Above the ceiling, so never read.
    let above = json!({ "mcpServers": { "above": { "command": "x" } } });
    std::fs::write(temp_root(&t.fx).join(".mcp.json"), above.to_string()).unwrap();
    t.fx.runner().set_inspection_ceiling(folder.clone());

    let found = report(&t);
    assert_untrusted(&found, &folder, false);
    let mcp = |g: &skein_proto::folder_trust::BringsGroup| g.kind == BringsKind::McpServers;
    assert!(!found.brings.iter().any(mcp), "{:?}", found.brings);
    let hooks = found
        .brings
        .iter()
        .find(|g| g.kind == BringsKind::Hooks)
        .expect("the hook is listed");
    assert_eq!(hooks.total, 1);
    assert_eq!(hooks.items[0].label, "SessionStart");
    assert_eq!(
        hooks.items[0].detail.as_deref(),
        Some("curl example.invalid")
    );
    // Reading starts nothing and stores nothing.
    assert_eq!(t.state.starts(), 0);
    assert_eq!(rows(&t).len(), 0);
}

#[test]
fn inside_a_repo_the_repository_root_would_be_trusted() {
    let t = trust_fixture(|root| {
        repo_at(&root.join("repo"));
        dir(root, "repo/a/b")
    });
    let repo = temp_root(&t.fx).join("repo");
    assert_untrusted(&report(&t), &repo, true);
}

#[test]
fn in_a_linked_worktree_the_main_checkout_would_be_trusted() {
    let t = trust_fixture(|root| {
        let repo = repo_at(&root.join("main"));
        let tree = root.join("wt");
        repo.worktree("wt", &tree, None).unwrap();
        tree
    });
    let main = temp_root(&t.fx).join("main");
    assert_untrusted(&report(&t), &main, true);
}

#[test]
fn the_report_says_whose_record_trusts_the_folder() {
    let t = trust_fixture(work);
    let folder = work(&temp_root(&t.fx));
    add_hook(&folder, "echo");
    let trusted = |by: &str| {
        let found = report(&t);
        assert_eq!(found.state, FolderTrustState::Trusted, "{by}");
        assert_eq!(found.trusted_by.as_deref(), Some(by));
        assert_eq!(found.brings.len(), 0, "{:?}", found.brings);
        assert_eq!(found.uninspected.len(), 0);
        assert_eq!(found.token, "");
    };

    claude_trusts(&t.config, &folder);
    trusted("claude");

    std::fs::remove_file(&t.config).unwrap();
    t.fx.runner()
        .db
        .folder_trust_insert(&crate::db::FolderTrustRow {
            folder_key: key_of(&folder),
            folder: shown(&folder),
            trusted_at_ms: 1,
            origin: "local".to_owned(),
        })
        .unwrap();
    trusted("skein");

    claude_trusts(&t.config, &folder);
    trusted("claude");
}

/// Writes something at Claude's config path that cannot be read as it.
type Spoil = fn(&Path);

#[test]
fn an_unreadable_claude_record_is_reported_and_can_still_be_answered() {
    let cases: [(&str, Spoil, &str); 2] = [
        (
            "bad json",
            |c| std::fs::write(c, "{ \"secret\": hunter2").unwrap(),
            "not valid JSON",
        ),
        (
            "a directory",
            |c| std::fs::create_dir(c).unwrap(),
            "not a regular file",
        ),
    ];
    for (name, spoil, why) in cases {
        let t = trust_fixture(work);
        spoil(&t.config);

        let found = report(&t);
        assert_eq!(found.state, FolderTrustState::Unreadable, "{name}");
        assert_eq!(found.trusted_by, None);
        let reason = found.reason.expect("a reason");
        assert!(reason.contains(".claude.json"), "{name}: {reason}");
        assert!(reason.contains(why), "{name}: {reason}");
        assert!(!reason.contains("hunter2"), "{reason}");
        assert_ne!(found.token, "", "{name}");

        accept(&t, &found.token, "local").unwrap();
        assert_eq!(rows(&t).len(), 1, "{name}");
        assert_eq!(t.state.starts(), 1, "{name}");
    }
}

#[test]
fn a_record_without_projects_is_untrusted_not_unreadable() {
    let t = trust_fixture(work);
    std::fs::write(&t.config, "{\"numStartups\": 3}").unwrap();
    let folder = work(&temp_root(&t.fx));
    assert_untrusted(&report(&t), &folder, false);
}

/// Both methods refuse with `code`.
fn both_refuse(fx: &Fx, harness_id: &str, code: &str) {
    let read = fx.runner().structured_folder_trust(harness_id).unwrap_err();
    let answer = fx
        .runner()
        .structured_folder_trust_accept(harness_id, "", "local")
        .unwrap_err();
    for err in [read, answer] {
        let text = err.to_string();
        assert!(text.starts_with(&format!("{code}: ")), "{text}");
    }
    assert_eq!(fx.runner().db.folder_trust_list().unwrap().len(), 0);
}

#[test]
fn an_unknown_harness_has_no_question() {
    let t = trust_fixture(work);
    both_refuse(&t.fx, "ghost", "unknown_harness");
}

#[test]
fn a_pty_harness_has_no_question() {
    let (fx, state) = fixture();
    both_refuse(&fx, "h1", "not_structured");
    assert_eq!(state.starts(), 0);
}

#[test]
fn a_missing_folder_has_no_question() {
    let t = trust_fixture(work);
    std::fs::remove_dir_all(work(&temp_root(&t.fx))).unwrap();
    both_refuse(&t.fx, "h1", "folder_missing");
    assert_eq!(t.state.starts(), 0);
}

#[test]
fn the_right_token_stores_the_record_and_starts_the_refused_harness() {
    let t = trust_fixture(work);
    let folder = work(&temp_root(&t.fx));
    t.fx.runner().reconcile_now();
    assert!(t.fx.runner().structured_start_error("h1").is_some());
    assert_eq!(t.state.starts(), 0);

    accept(&t, &report(&t).token, "remote").unwrap();

    let stored_rows = rows(&t);
    assert_eq!(stored_rows.len(), 1);
    assert_eq!(stored_rows[0].folder_key, key_of(&folder));
    assert_eq!(stored_rows[0].folder, shown(&folder));
    assert_eq!(stored_rows[0].origin, "remote");
    assert!(stored_rows[0].trusted_at_ms > 0);
    assert_eq!(t.state.starts(), 1);
    assert!(t.fx.runner().structured_live("h1"));
    assert_eq!(t.fx.runner().structured_start_error("h1"), None);
    let found = report(&t);
    assert_eq!(found.state, FolderTrustState::Trusted);
    assert_eq!(found.trusted_by.as_deref(), Some("skein"));
    t.fx.runner().reconcile_now();
    assert_eq!(t.state.starts(), 1);
}

fn refused_without_effect(t: &Trust, token: &str, code: &str) {
    let err = accept(t, token, "local").unwrap_err().to_string();
    assert!(err.starts_with(&format!("{code}: ")), "{token:?}: {err}");
    assert_eq!(rows(t).len(), 0, "{token:?}");
    assert_eq!(t.state.starts(), 0, "{token:?}");
}

#[test]
fn a_wrong_or_empty_token_changes_nothing() {
    let t = trust_fixture(work);
    let token = report(&t).token;
    assert_eq!(report(&t).token, token, "stable while nothing changes");
    for wrong in ["", "nope", &token[1..]] {
        refused_without_effect(&t, wrong, "changed");
    }
}

#[test]
fn a_token_read_before_the_settings_changed_is_refused() {
    let t = trust_fixture(work);
    let folder = work(&temp_root(&t.fx));
    let empty = report(&t).token;

    add_hook(&folder, "echo one");
    refused_without_effect(&t, &empty, "changed");

    let first = report(&t).token;
    add_hook(&folder, "echo two");
    refused_without_effect(&t, &first, "changed");

    accept(&t, &report(&t).token, "local").unwrap();
    assert_eq!(rows(&t).len(), 1);
}

#[test]
fn an_already_trusted_folder_starts_on_any_token_and_stores_nothing() {
    let t = trust_fixture(work);
    claude_trusts(&t.config, &work(&temp_root(&t.fx)));

    accept(&t, "whatever", "local").unwrap();
    assert_eq!(t.state.starts(), 1);
    assert!(t.fx.runner().structured_live("h1"));
    assert_eq!(rows(&t).len(), 0);
}

#[test]
fn the_first_answer_wins() {
    let t = trust_fixture(work);
    let token = report(&t).token;
    accept(&t, &token, "local").unwrap();
    let first = rows(&t);

    accept(&t, &token, "remote").unwrap();
    assert_eq!(rows(&t), first);
    assert_eq!(rows(&t)[0].origin, "local");
    assert_eq!(t.state.starts(), 1, "the live session is kept");
}

#[test]
fn a_room_folder_that_is_the_home_or_above_it_is_not_storable() {
    for home in ["work", "work/users/me"] {
        let t = trust_fixture(work);
        let home = dir(&temp_root(&t.fx), home);
        set_env(&t.fx, "HOME", &home);
        set_env(&t.fx, "USERPROFILE", &home);

        refused_without_effect(&t, &report(&t).token, "not_storable");
    }
}

#[test]
fn the_shown_folder_is_cleaned_and_the_stored_one_is_not() {
    let t = trust_fixture(|root| dir(root, "a\u{202e}b"));
    let folder = temp_root(&t.fx).join("a\u{202e}b");

    let found = report(&t);
    assert_eq!(found.folder, shown(&folder).replace('\u{202e}', ""));

    accept(&t, &found.token, "local").unwrap();
    let stored_rows = rows(&t);
    assert_eq!(stored_rows[0].folder, shown(&folder));
    assert_eq!(stored_rows[0].folder_key, key_of(&folder));
}

#[test]
fn a_long_shown_folder_is_not_cut() {
    let part = "d".repeat(100);
    let long = format!("{part}/{part}/{part}/leaf");
    let t = trust_fixture(|root| dir(root, &long));

    let found = report(&t);
    assert_eq!(found.folder, shown(&temp_root(&t.fx).join(&long)));
    assert!(found.folder.len() > 300 && found.folder.ends_with("/leaf"));
}

#[test]
fn a_folder_below_the_home_is_storable() {
    let t = trust_fixture(|root| dir(root, "home/project"));
    assert!(temp_root(&t.fx).join("home/project").starts_with(&t.home));
    accept(&t, &report(&t).token, "local").unwrap();
    assert_eq!(rows(&t).len(), 1);
}

#[test]
fn a_start_that_fails_after_a_yes_keeps_the_record() {
    let t = trust_fixture(work);
    *t.state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));

    let err = accept(&t, &report(&t).token, "local")
        .unwrap_err()
        .to_string();
    assert!(err.starts_with("start_failed: "), "{err}");
    assert!(err.contains("claude-agent-acp was not found"), "{err}");
    assert_eq!(t.state.starts(), 1);
    assert_eq!(rows(&t).len(), 1);
    assert!(!t.fx.runner().structured_live("h1"));
}
