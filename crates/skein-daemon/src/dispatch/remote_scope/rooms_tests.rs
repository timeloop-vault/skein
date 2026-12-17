//! Rules 2 to 6 of the remote scope through `dispatch_with` (#982): room
//! commands, worktrees, no root, stored rooms, the local origin.

// The helpers take the json! literal at each call site by value.
#![allow(clippy::needless_pass_by_value)]

use serde_json::{Value, json};
use skein_proto::{Reply, Response};

use super::family_tests::{Env, env, local, remote, s};
use super::link_support::make_symlink;
use crate::dispatch::test_support::test_dispatcher;

fn room_json(id: &str, cwd: &str) -> Value {
    json!({"id": id, "name": id, "task": "", "status": "idle", "badge": 0,
           "harnesses": [], "activeHarnessId": "", "cwd": cwd})
}

fn execute(cmd: Value) -> Value {
    json!({"group": "rooms", "request": {"type": "execute", "clientId": "c", "commands": [cmd]}})
}

fn create(room: Value) -> Value {
    execute(json!({"type": "createRoom", "room": room}))
}

fn load() -> Value {
    json!({"group": "rooms", "request": {"type": "load"}})
}

async fn loaded(e: &Env) {
    assert!(local(&e.d, load()).await.is_ok());
}

fn harness_json(cwd: &str) -> Value {
    json!({"id": "h2", "kind": "shell", "name": "sh", "status": "idle",
           "model": "", "tokens": "", "cwd": cwd})
}

fn git(ty: &str, fields: Value) -> Value {
    let mut r = json!({"type": ty});
    r.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    json!({"group": "git", "request": r})
}

fn stored(e: &Env) -> usize {
    e.d.rooms.rooms().len()
}

fn ok(r: &Response) -> &Reply {
    r.as_ref().unwrap_or_else(|c| panic!("refused: {c}"))
}

#[tokio::test(flavor = "multi_thread")]
async fn create_room_outside_the_root_is_refused_and_stores_nothing() {
    let e = env();
    loaded(&e).await;
    let out = s(&e.outside);
    let under = s(&e.root.join("r"));
    let mut with_repo = room_json("r2", &under);
    with_repo["repoRoot"] = json!(out);
    for (what, room) in [("cwd", room_json("r1", &out)), ("repoRoot", with_repo)] {
        let r = remote(&e.d, create(room)).await;
        assert_eq!(r.unwrap_err(), "outside_workspace_root", "{what}");
    }
    assert_eq!(stored(&e), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn create_room_through_a_link_out_of_the_root_is_refused() {
    let e = env();
    loaded(&e).await;
    let link = e.root.join("link");
    if !make_symlink(&e.outside, &link) {
        eprintln!("skipped: cannot create a directory symlink here");
        return;
    }
    eprintln!("ran: symlink create_room");
    let r = remote(&e.d, create(room_json("r1", &s(&link)))).await;
    assert_eq!(r.unwrap_err(), "outside_workspace_root");
    assert_eq!(stored(&e), 0);
    #[cfg(windows)]
    {
        let junction = e.root.join("junction");
        if super::link_support::make_junction(&e.outside, &junction) {
            eprintln!("ran: junction create_room");
            let r = remote(&e.d, create(room_json("r2", &s(&junction)))).await;
            assert_eq!(r.unwrap_err(), "outside_workspace_root");
            assert_eq!(stored(&e), 0);
        } else {
            eprintln!("skipped: cannot create a junction here");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_create_room_under_the_root_is_accepted_and_stored() {
    let e = env();
    loaded(&e).await;
    let under = e.root.join("r1");
    std::fs::create_dir_all(&under).unwrap();
    let r = remote(&e.d, create(room_json("r1", &s(&under)))).await;
    ok(&r);
    assert_eq!(stored(&e), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn repoint_and_patch_room_outside_the_root_are_refused() {
    let e = env();
    loaded(&e).await;
    let under = e.root.join("r1");
    std::fs::create_dir_all(&under).unwrap();
    ok(&remote(&e.d, create(room_json("r1", &s(&under)))).await);
    let out = s(&e.outside);
    let repoint = execute(json!({"type": "repointRoom", "roomId": "r1", "cwd": out}));
    assert_eq!(
        remote(&e.d, repoint).await.unwrap_err(),
        "outside_workspace_root"
    );
    let patch = execute(
        json!({"type": "patchRoom", "roomId": "r1", "expectedRevision": 1,
                               "fields": {"cwd": out}}),
    );
    assert_eq!(
        remote(&e.d, patch).await.unwrap_err(),
        "outside_workspace_root"
    );
    let kept = e.d.rooms.rooms();
    assert_eq!(kept[0].cwd.as_deref(), Some(s(&under).as_str()));
}

#[tokio::test(flavor = "multi_thread")]
async fn harness_cwd_outside_the_scope_is_refused() {
    let e = env();
    loaded(&e).await;
    let under = e.root.join("r1");
    std::fs::create_dir_all(&under).unwrap();
    ok(&remote(&e.d, create(room_json("r1", &s(&under)))).await);
    let out = s(&e.outside);
    let add = execute(json!({"type": "addHarness", "roomId": "r1", "harness": harness_json(&out)}));
    assert_eq!(remote(&e.d, add).await.unwrap_err(), "outside_remote_scope");
    let patch = execute(
        json!({"type": "patchHarness", "roomId": "r1", "harnessId": "h2",
                               "expectedRevision": 1, "fields": {"cwd": out}}),
    );
    assert_eq!(
        remote(&e.d, patch).await.unwrap_err(),
        "outside_remote_scope"
    );
    assert!(e.d.rooms.rooms()[0].harnesses.iter().all(|h| h.id != "h2"));
}

#[tokio::test(flavor = "multi_thread")]
async fn add_worktree_outside_the_root_is_refused_and_makes_no_directory() {
    let e = env();
    let (out, under) = (s(&e.outside), s(&e.root));
    let wt_out = e.outside.join("wt");
    let r = remote(
        &e.d,
        git(
            "addWorktree",
            json!({"repoPath": under, "branch": "b", "baseBranch": "main", "worktreePath": s(&wt_out)}),
        ),
    )
    .await;
    assert_eq!(r.unwrap_err(), "outside_workspace_root");
    let wt_in = e.root.join("wt");
    let r = remote(
        &e.d,
        git(
            "addWorktree",
            json!({"repoPath": out, "branch": "b", "baseBranch": "main", "worktreePath": s(&wt_in)}),
        ),
    )
    .await;
    assert_eq!(r.unwrap_err(), "outside_workspace_root");
    assert!(!wt_out.exists() && !wt_in.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_workspace_root_remote_paths_and_creates_are_refused() {
    let tmp = tempfile::TempDir::new().unwrap();
    let d = test_dispatcher(&tmp.path().join("data"));
    let dir = tmp.path().join("elsewhere");
    std::fs::create_dir_all(&dir).unwrap();
    let r = remote(&d, git("inspectFolder", json!({"path": s(&dir)}))).await;
    assert_eq!(r.unwrap_err(), "no_workspace_root");
    assert!(local(&d, load()).await.is_ok());
    let r = remote(&d, create(room_json("r1", &s(&dir)))).await;
    assert_eq!(r.unwrap_err(), "no_workspace_root");
    assert!(d.rooms.rooms().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_room_folder_outside_the_root_is_in_scope() {
    let e = env();
    let live = e.outside.join("live");
    let archived = e.outside.join("archived");
    for p in [&live, &archived] {
        std::fs::create_dir_all(p).unwrap();
    }
    let mut a = room_json("r2", &s(&archived));
    a["archived"] = json!(1);
    let rooms = vec![
        serde_json::from_value(room_json("r1", &s(&live))).unwrap(),
        serde_json::from_value(a).unwrap(),
    ];
    e.d.db.save_all(&rooms).unwrap();
    for dir in [&live, &archived] {
        let list = json!({"group": "fs", "request": {"type": "listDir", "path": s(dir)}});
        ok(&remote(&e.d, list).await);
        let status = git("status", json!({"path": s(dir)}));
        if let Err(code) = remote(&e.d, status).await {
            assert!(
                !code.starts_with("outside_") && !code.starts_with("no_"),
                "{code}"
            );
        }
    }
    // A sibling of the stored folders is still out.
    let list = json!({"group": "fs", "request": {"type": "listDir", "path": s(&e.outside)}});
    assert_eq!(
        remote(&e.d, list).await.unwrap_err(),
        "outside_remote_scope"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_origin_is_not_gated() {
    let e = env();
    loaded(&e).await;
    let out = s(&e.outside);
    ok(&local(&e.d, git("isRepo", json!({"path": out}))).await);
    ok(&local(&e.d, create(room_json("r1", &out))).await);
    assert_eq!(stored(&e), 1);
    // Not refused as `local_only` (the gate's code); the stop itself is the
    // daemon's own and is allowed here.
    let stop = json!({"group": "daemon", "request": {"type": "stop"}});
    if let Err(code) = local(&e.d, stop).await {
        assert_ne!(code, "local_only");
    }
}
