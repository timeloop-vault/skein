//! The room gate's evaluation table (#842): what `evaluate_room` finds for
//! each folder state. Fixture repos are built with `git2`, never a bare `git`.

use std::path::Path;

use serde_json::json;
use skein_proto::rooms::{RepoIdentity, Room, RoomGate};
use tempfile::TempDir;

use super::{FolderState, RoomVerdict, evaluate_room, folder_state};
use crate::git::{repo_identity_impl, repo_root_for_path};

mod actions;
mod apply;

/// A repo with one root commit; `tag` makes its content (so its root id)
/// differ from every other fixture's, whatever the clock says.
pub(super) fn repo(tag: &str) -> TempDir {
    let dir = TempDir::new().unwrap();
    let repo = git2::Repository::init(dir.path()).unwrap();
    std::fs::write(dir.path().join("a.txt"), format!("{tag}\n")).unwrap();
    let mut index = repo.index().unwrap();
    index.add_path(Path::new("a.txt")).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("t", "t@example.com").unwrap();
    repo.commit(Some("HEAD"), &sig, &sig, tag, &tree, &[])
        .unwrap();
    dir
}

pub(super) fn identity_of(path: &Path) -> RepoIdentity {
    let dto = repo_identity_impl(&path.to_string_lossy())
        .unwrap()
        .unwrap();
    RepoIdentity {
        root_commits: dto.root_commits,
        origin_url: None,
    }
}

pub(super) fn room_at(id: &str, cwd: &Path) -> Room {
    serde_json::from_value(json!({
        "id": id, "name": id, "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": cwd.to_string_lossy(),
    }))
    .unwrap()
}

pub(super) fn derived_root(path: &Path) -> String {
    repo_root_for_path(path).expect("a repo has a root")
}

pub(super) fn missing(parent: &Path) -> std::path::PathBuf {
    parent.join("does-not-exist")
}

#[test]
fn folder_state_tells_a_directory_a_gone_path_and_a_file_apart() {
    let dir = TempDir::new().unwrap();
    assert_eq!(folder_state(dir.path()), FolderState::Present);
    assert_eq!(folder_state(&missing(dir.path())), FolderState::Missing);
    let file = dir.path().join("a-file");
    std::fs::write(&file, "x").unwrap();
    assert_eq!(
        folder_state(&file),
        FolderState::Missing,
        "a file is no folder"
    );
    assert_eq!(
        folder_state(&file.join("below")),
        FolderState::Missing,
        "a path below a file"
    );
}

#[test]
fn a_missing_folder_gates_and_leaves_identity_and_root_alone() {
    let other = repo("other");
    let gone = TempDir::new().unwrap();
    let mut room = room_at("r1", &missing(gone.path()));
    room.repo_identity = Some(identity_of(other.path()));
    room.repo_root = Some("/old/root".into());

    let v = evaluate_room(&room);
    assert_eq!(v.gate, Some(RoomGate::MissingFolder));
    assert_eq!(v.repo_root, None);
    assert_eq!(v.repo_identity, None);
    assert_eq!(v.cwd, room.cwd);
    assert!(!v.archived);
}

#[test]
fn a_room_with_no_cwd_is_never_gated() {
    let mut room = room_at("r1", Path::new("x"));
    room.cwd = None;
    let v = evaluate_room(&room);
    assert_eq!(
        v,
        RoomVerdict {
            room_id: "r1".into(),
            cwd: None,
            archived: false,
            stored_identity: None,
            gate: None,
            repo_root: None,
            repo_identity: None,
            keep_gate: false,
        }
    );
}

#[test]
fn the_same_repo_is_not_gated() {
    let dir = repo("same");
    let mut room = room_at("r1", dir.path());
    room.repo_identity = Some(identity_of(dir.path()));
    room.repo_root = Some(derived_root(dir.path()));

    let v = evaluate_room(&room);
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_root, None, "already the derived root");
    assert_eq!(v.repo_identity, None, "one is stored already");
}

#[test]
fn a_different_repo_gates_and_keeps_what_is_stored() {
    let a = repo("repo a");
    let b = repo("repo b");
    assert_ne!(identity_of(a.path()), identity_of(b.path()));
    let mut room = room_at("r1", b.path());
    room.repo_identity = Some(identity_of(a.path()));
    room.repo_root = Some("/old/root".into());

    let v = evaluate_room(&room);
    assert_eq!(v.gate, Some(RoomGate::RepoMismatch));
    assert_eq!(v.repo_root, None);
    assert_eq!(v.repo_identity, None);
}

#[test]
fn nothing_stored_and_a_repo_backfills_with_no_gate() {
    let dir = repo("fresh");
    let room = room_at("r1", dir.path());

    let v = evaluate_room(&room);
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_identity, Some(identity_of(dir.path())));
    assert_eq!(v.repo_root, Some(derived_root(dir.path())));
}

#[test]
fn nothing_stored_and_a_plain_folder_stores_nothing() {
    let dir = TempDir::new().unwrap();
    let mut room = room_at("r1", dir.path());
    room.repo_root = Some("/kept".into());

    let v = evaluate_room(&room);
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_identity, None);
    assert_eq!(v.repo_root, None, "never cleared");
}

#[test]
fn nothing_stored_and_a_repo_with_no_commits_stores_no_identity() {
    let dir = TempDir::new().unwrap();
    git2::Repository::init(dir.path()).unwrap();
    let v = evaluate_room(&room_at("r1", dir.path()));
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_identity, None, "an unborn HEAD has no root commit");
}

#[test]
fn a_stored_identity_and_a_plain_folder_is_a_mismatch() {
    let a = repo("a");
    let plain = TempDir::new().unwrap();
    let mut room = room_at("r1", plain.path());
    room.repo_identity = Some(identity_of(a.path()));

    assert_eq!(evaluate_room(&room).gate, Some(RoomGate::RepoMismatch));
}

#[test]
fn a_stored_identity_and_an_unborn_head_is_a_mismatch() {
    let a = repo("a");
    let unborn = TempDir::new().unwrap();
    git2::Repository::init(unborn.path()).unwrap();
    let mut room = room_at("r1", unborn.path());
    room.repo_identity = Some(identity_of(a.path()));

    assert_eq!(evaluate_room(&room).gate, Some(RoomGate::RepoMismatch));
}

/// A shallow clone cannot vouch either way: libgit2 honours `.git/shallow`,
/// which a fixture can write by hand (as the git.rs tests do).
pub(super) fn make_shallow(dir: &Path) {
    let head = git2::Repository::open(dir)
        .unwrap()
        .head()
        .unwrap()
        .target()
        .unwrap();
    std::fs::write(dir.join(".git").join("shallow"), format!("{head}\n")).unwrap();
}

#[test]
fn a_shallow_repo_is_unknown_never_stored_and_never_flagged() {
    // Nothing stored: no identity is taken from a graft boundary.
    let dir = repo("shallow");
    let stored = identity_of(dir.path());
    make_shallow(dir.path());
    let v = evaluate_room(&room_at("r1", dir.path()));
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_identity, None);

    // Something stored: the check is unknown, not a mismatch.
    let mut room = room_at("r1", dir.path());
    room.repo_identity = Some(stored);
    assert_eq!(evaluate_room(&room).gate, None);
}

#[test]
fn an_archived_room_is_never_gated_but_still_backfills() {
    // A missing folder.
    let gone = TempDir::new().unwrap();
    let mut room = room_at("r1", &missing(gone.path()));
    room.archived = Some(5);
    let v = evaluate_room(&room);
    assert!(v.archived);
    assert_eq!(v.gate, None);

    // A different repo: no gate.
    let a = repo("a");
    let b = repo("b");
    let mut room = room_at("r1", b.path());
    room.archived = Some(5);
    room.repo_identity = Some(identity_of(a.path()));
    assert_eq!(evaluate_room(&room).gate, None);

    // A repo with nothing stored: the backfill still happens.
    let dir = repo("archived");
    let mut room = room_at("r1", dir.path());
    room.archived = Some(5);
    let v = evaluate_room(&room);
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_identity, Some(identity_of(dir.path())));
    assert_eq!(v.repo_root, Some(derived_root(dir.path())));
}

#[test]
fn repo_root_is_taken_by_a_room_with_none_and_only_re_derived_on_the_same_repo() {
    let dir = repo("roots");
    let derived = derived_root(dir.path());

    // None stored: takes the derived one.
    let v = evaluate_room(&room_at("r1", dir.path()));
    assert_eq!(v.repo_root.as_deref(), Some(derived.as_str()));

    // One stored, identity says Same: the derived one wins.
    let mut same = room_at("r1", dir.path());
    same.repo_root = Some("/moved/away".into());
    same.repo_identity = Some(identity_of(dir.path()));
    let v = evaluate_room(&same);
    assert_eq!(v.gate, None);
    assert_eq!(v.repo_root.as_deref(), Some(derived.as_str()));

    // One stored, nothing to compare (Unknown): the stored one stays.
    let mut unknown = room_at("r1", dir.path());
    unknown.repo_root = Some("/moved/away".into());
    assert_eq!(evaluate_room(&unknown).repo_root, None);

    // One stored and equal to the derived: nothing to write.
    let mut equal = room_at("r1", dir.path());
    equal.repo_root = Some(derived);
    assert_eq!(evaluate_room(&equal).repo_root, None);
}
