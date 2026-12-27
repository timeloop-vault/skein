//! The start check with Skein's own record (#1120): which folders a record
//! covers, what a refusal's stream marker says, and a record that cannot be
//! read.

use std::path::Path;

use skein_proto::harness_update::HarnessUpdate;

use super::folder_trust::{Trust, dir, repo_at, temp_root, trust_fixture, work};
use super::stream::{labels, watch};
use super::*;
use crate::db::FolderTrustRow;
use crate::structured::stream::START_FAILED_TAG;
use crate::structured::trust::key_of;

/// Only Skein's record says `folder` is trusted: Claude's is never written.
fn skein_trusts(t: &Trust, folder: &Path) {
    t.fx.runner()
        .db
        .folder_trust_insert(&FolderTrustRow {
            folder_key: key_of(folder),
            folder: folder.to_string_lossy().into_owned(),
            trusted_at_ms: 1,
            origin: "local".to_owned(),
        })
        .unwrap();
}

fn starts(t: &Trust) {
    t.fx.runner().reconcile_now();
    assert_eq!(t.fx.runner().structured_start_error("h1"), None);
    assert_eq!(t.state.starts(), 1);
    assert!(t.fx.runner().structured_live("h1"));
}

pub(super) fn marker(why: &str, code: Option<&str>) -> String {
    let mut raw = json!({ "message": why });
    if let Some(code) = code {
        raw["code"] = code.into();
    }
    let item = HarnessUpdate::Unknown {
        tag: START_FAILED_TAG.to_owned(),
        raw,
    };
    format!("other {item:?}")
}

fn refused(t: &Trust) {
    let seen = watch(&t.fx);
    t.fx.runner().reconcile_now();
    let why = t.fx.runner().structured_start_error("h1").expect("refused");
    assert_eq!(labels(&seen), [marker(&why, Some("folder_untrusted"))]);
    assert_eq!(t.state.starts(), 0);
}

#[test]
fn skeins_record_alone_lets_the_start_proceed() {
    let t = trust_fixture(work);
    skein_trusts(&t, &work(&temp_root(&t.fx)));
    starts(&t);
}

#[test]
fn a_record_on_the_repository_root_covers_a_subfolder() {
    let t = trust_fixture(|root| {
        repo_at(&root.join("repo"));
        dir(root, "repo/a/b")
    });
    skein_trusts(&t, &temp_root(&t.fx).join("repo"));
    starts(&t);
}

#[test]
fn a_record_on_the_main_checkout_covers_a_linked_worktree() {
    let t = trust_fixture(|root| {
        let repo = repo_at(&root.join("main"));
        let tree = root.join("wt");
        repo.worktree("wt", &tree, None).unwrap();
        tree
    });
    skein_trusts(&t, &temp_root(&t.fx).join("main"));
    starts(&t);
}

#[test]
fn a_record_on_a_parent_does_not_cover_a_repository_inside_it() {
    let t = trust_fixture(|root| {
        repo_at(&root.join("parent/repo"));
        root.join("parent/repo")
    });
    skein_trusts(&t, &temp_root(&t.fx).join("parent"));
    refused(&t);
}

#[test]
fn a_forged_worktree_is_not_covered_by_the_main_checkouts_record() {
    let t = trust_fixture(|root| {
        repo_at(&root.join("trusted"));
        let evil = dir(root, "evil");
        let admin = dir(root, "evil/x");
        std::fs::write(evil.join(".git"), "gitdir: ./x\n").unwrap();
        std::fs::write(admin.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let back = format!("{}\n", evil.join(".git").display());
        std::fs::write(admin.join("gitdir"), back).unwrap();
        let common = format!("{}\n", root.join("trusted/.git").display());
        std::fs::write(admin.join("commondir"), common).unwrap();
        evil
    });
    skein_trusts(&t, &temp_root(&t.fx).join("trusted"));
    refused(&t);
}

#[test]
fn a_failure_that_is_not_about_trust_has_no_code() {
    let t = trust_fixture(work);
    skein_trusts(&t, &work(&temp_root(&t.fx)));
    *t.state.fail.lock() = Some(SessionError::Adapter(AdapterError::NotFound));
    let seen = watch(&t.fx);
    t.fx.runner().reconcile_now();

    let why = t.fx.runner().structured_start_error("h1").unwrap();
    assert_eq!(labels(&seen), [marker(&why, None)]);
}

#[test]
fn a_record_that_cannot_be_read_does_not_count() {
    let t = trust_fixture(work);
    skein_trusts(&t, &work(&temp_root(&t.fx)));
    let paths = Paths {
        data_dir: t.fx.dir.path().join("data"),
        resource_dir: Err("no bundle in tests".to_owned()),
    };
    rusqlite::Connection::open(paths.db_path())
        .unwrap()
        .execute_batch("DROP TABLE folder_trust")
        .unwrap();

    refused(&t);
    // The question cannot be read or answered either.
    let err = t.fx.runner().structured_folder_trust("h1").unwrap_err();
    assert!(err.to_string().starts_with("store_failed: "), "{err}");
    let err =
        t.fx.runner()
            .structured_folder_trust_accept("h1", "any", "local")
            .unwrap_err();
    assert!(err.to_string().starts_with("store_failed: "), "{err}");
    assert_eq!(t.state.starts(), 0);
}
