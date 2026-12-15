//! The two gate actions: `recheck_gate` and `confirm_same_repo` (#842).

use skein_proto::rooms::{Room, RoomGate};
use tempfile::TempDir;

use super::apply::Fx;
use super::{derived_root, identity_of, make_shallow, missing, repo, room_at};
use crate::room_gate::{GATE_ORIGIN, confirm_same_repo, recheck_gate};

/// A room whose folder is `b` but whose stored identity is repo `a`'s.
fn mismatched(a: &TempDir, b: &TempDir) -> Room {
    let mut room = room_at("r1", b.path());
    room.repo_identity = Some(identity_of(a.path()));
    room.repo_root = Some("/old/root".into());
    room.gate = Some(RoomGate::RepoMismatch);
    room
}

/// Nothing was written or broadcast.
fn assert_untouched(fx: &Fx, before: &Room) {
    assert_eq!(
        serde_json::to_value(fx.room("r1")).unwrap(),
        serde_json::to_value(before).unwrap()
    );
    assert!(fx.events().is_empty());
}

#[test]
fn recheck_sets_keeps_and_clears_a_gate_as_the_folder_changes() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("later");
    let fx = Fx::with_rooms(&[room_at("r1", &path)]);

    // Missing: set, and returned.
    assert_eq!(
        recheck_gate(&fx.store, "r1").unwrap(),
        Some(RoomGate::MissingFolder)
    );
    assert_eq!(fx.room("r1").gate, Some(RoomGate::MissingFolder));
    let events = fx.events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].origin, GATE_ORIGIN);

    // Still missing: kept, nothing written.
    let revision = fx.room("r1").revision;
    assert_eq!(
        recheck_gate(&fx.store, "r1").unwrap(),
        Some(RoomGate::MissingFolder)
    );
    assert_eq!(fx.room("r1").revision, revision);
    assert!(fx.events().is_empty());

    // The folder appears: cleared.
    std::fs::create_dir(&path).unwrap();
    assert_eq!(recheck_gate(&fx.store, "r1").unwrap(), None);
    assert_eq!(fx.room("r1").gate, None);
    assert_eq!(fx.events().len(), 1);
}

#[test]
fn recheck_finds_a_repo_mismatch_and_clears_it_when_the_repo_is_back() {
    let a = repo("recheck a");
    let b = repo("recheck b");
    let mut room = mismatched(&a, &b);
    room.gate = None;
    let fx = Fx::with_rooms(&[room]);

    assert_eq!(
        recheck_gate(&fx.store, "r1").unwrap(),
        Some(RoomGate::RepoMismatch)
    );
    let stored = fx.room("r1");
    assert_eq!(stored.repo_root.as_deref(), Some("/old/root"));
    assert_eq!(stored.repo_identity, Some(identity_of(a.path())));

    // The room's folder is put back to the right repo.
    fx.store
        .edit_room("test", "r1", |r| {
            r.cwd = Some(a.path().to_string_lossy().into_owned());
        })
        .unwrap();
    assert_eq!(recheck_gate(&fx.store, "r1").unwrap(), None);
    assert_eq!(fx.room("r1").gate, None);
}

#[test]
fn both_actions_refuse_an_unknown_room() {
    let fx = Fx::with_rooms(&[]);
    assert_eq!(
        recheck_gate(&fx.store, "ghost").unwrap_err(),
        "unknown_room"
    );
    assert_eq!(
        confirm_same_repo(&fx.store, "ghost").unwrap_err(),
        "unknown_room"
    );
    assert!(fx.events().is_empty());
}

#[test]
fn confirm_stores_the_identity_clears_the_gate_and_rederives_the_root() {
    let a = repo("confirm a");
    let b = repo("confirm b");
    let fx = Fx::with_rooms(&[mismatched(&a, &b)]);
    let before = fx.room("r1");

    assert_eq!(confirm_same_repo(&fx.store, "r1").unwrap(), None);

    let after = fx.room("r1");
    assert_eq!(after.repo_identity, Some(identity_of(b.path())));
    assert_eq!(after.gate, None);
    assert_eq!(after.repo_root, Some(derived_root(b.path())));
    assert_eq!(after.revision, before.revision + 1);
    let events = fx.events();
    assert_eq!(events.len(), 1, "one edit, one event");
    assert_eq!(events[0].origin, GATE_ORIGIN);

    // Now the folder agrees with the stored identity.
    assert_eq!(recheck_gate(&fx.store, "r1").unwrap(), None);
    assert!(fx.events().is_empty());
}

#[test]
fn confirm_on_a_missing_folder_or_no_cwd_is_folder_missing_and_writes_nothing() {
    let a = repo("missing a");
    let gone = TempDir::new().unwrap();
    let mut room = room_at("r1", &missing(gone.path()));
    room.repo_identity = Some(identity_of(a.path()));
    room.gate = Some(RoomGate::MissingFolder);
    let fx = Fx::with_rooms(&[room]);
    let before = fx.room("r1");
    assert_eq!(
        confirm_same_repo(&fx.store, "r1").unwrap_err(),
        "folder_missing"
    );
    assert_untouched(&fx, &before);

    let mut no_cwd = room_at("r1", gone.path());
    no_cwd.cwd = None;
    let fx = Fx::with_rooms(&[no_cwd]);
    let before = fx.room("r1");
    assert_eq!(
        confirm_same_repo(&fx.store, "r1").unwrap_err(),
        "folder_missing"
    );
    assert_untouched(&fx, &before);
}

#[test]
fn confirm_on_a_plain_folder_is_not_storable_and_writes_nothing() {
    let a = repo("plain a");
    let plain = TempDir::new().unwrap();
    let fx = Fx::with_rooms(&[mismatched(&a, &plain)]);
    let before = fx.room("r1");
    assert_eq!(
        confirm_same_repo(&fx.store, "r1").unwrap_err(),
        "not_storable"
    );
    assert_untouched(&fx, &before);
}

#[test]
fn confirm_on_a_repo_with_no_commits_is_not_storable_and_writes_nothing() {
    let a = repo("unborn a");
    let unborn = TempDir::new().unwrap();
    git2::Repository::init(unborn.path()).unwrap();
    let fx = Fx::with_rooms(&[mismatched(&a, &unborn)]);
    let before = fx.room("r1");
    assert_eq!(
        confirm_same_repo(&fx.store, "r1").unwrap_err(),
        "not_storable"
    );
    assert_untouched(&fx, &before);
}

#[test]
fn confirm_on_a_shallow_repo_is_not_storable_and_writes_nothing() {
    let a = repo("shallow a");
    let b = repo("shallow b");
    make_shallow(b.path());
    let fx = Fx::with_rooms(&[mismatched(&a, &b)]);
    let before = fx.room("r1");
    assert_eq!(
        confirm_same_repo(&fx.store, "r1").unwrap_err(),
        "not_storable"
    );
    assert_untouched(&fx, &before);
}
