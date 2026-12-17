//! The review path rule and `request_now` through the gate (#982): the gate
//! names the same file the review handlers use (`relative_key`, then
//! `abs_path`), and a non-yielding request checks inline in a one-poll call.

// The helpers take the json! literal at each call site by value.
#![allow(clippy::needless_pass_by_value)]

use serde_json::{Value, json};
use skein_proto::Response;

use super::family_tests::{Env, env, group, remote, request, s};
use crate::dispatch::RequestContext;
use crate::transport::{DaemonLink, InProcessLink};

use super::GATE_CODES;

fn file(cwd: &str, path: &str) -> Value {
    group(
        "reviewSurface",
        "file",
        json!({"roomId": "x", "cwd": cwd, "path": path, "scope": null, "commitSha": null}),
    )
}

fn image(cwd: &str, path: &str) -> Value {
    group(
        "reviewSurface",
        "imageBytes",
        json!({"roomId": "x", "cwd": cwd, "path": path, "scope": null,
               "commitSha": null, "side": "new"}),
    )
}

fn thread(cwd: &str, path: &str) -> Value {
    group(
        "reviewSurface",
        "addThread",
        json!({"roomId": "x", "cwd": cwd, "thread": {"filePath": path}}),
    )
}

fn accept(cwd: &str, path: &str) -> Value {
    group(
        "review",
        "accept",
        json!({"roomId": "x", "cwd": cwd, "path": path, "hunks": [], "contentHash": null}),
    )
}

fn reject(cwd: &str, path: &str) -> Value {
    group(
        "review",
        "reject",
        json!({"roomId": "x", "cwd": cwd, "path": path, "hunks": [], "contentHash": null}),
    )
}

fn passed_the_gate(r: &Response) -> bool {
    r.as_ref()
        .err()
        .is_none_or(|c| !GATE_CODES.contains(&c.as_str()))
}

fn env_with_files() -> (Env, String) {
    let e = env();
    let ws = s(&e.root);
    std::fs::create_dir_all(e.root.join("src")).unwrap();
    std::fs::write(e.outside.join("secret.txt"), "x").unwrap();
    std::fs::write(e.root.parent().unwrap().join("up.txt"), "x").unwrap();
    (e, ws)
}

#[tokio::test(flavor = "multi_thread")]
async fn backslash_and_dot_dot_paths_to_existing_outside_files_are_refused() {
    let (e, ws) = env_with_files();
    let abs_out = s(&e.outside.join("secret.txt"));
    for p in [
        "x\\..\\..\\..\\outside\\secret.txt",
        "..\\up.txt",
        "..\\..\\outside\\secret.txt",
        "../up.txt",
        "../outside/secret.txt",
        "src/../../up.txt",
        abs_out.as_str(),
    ] {
        for (what, req) in [
            ("file", file(&ws, p)),
            ("imageBytes", image(&ws, p)),
            ("addThread", thread(&ws, p)),
        ] {
            let r = remote(&e.d, req).await;
            assert_eq!(r.unwrap_err(), "not_relative", "{what} {p}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_absolute_path_in_another_scoped_room_is_refused() {
    let (e, ws) = env_with_files();
    let other = e.outside.join("room2");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("a.txt"), "x").unwrap();
    let room = serde_json::from_value(json!({
        "id": "r2", "name": "r2", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": s(&other)}))
    .unwrap();
    e.d.db.save_all(&[room]).unwrap();
    let p = s(&other.join("a.txt"));
    for req in [file(&ws, &p), thread(&ws, &p)] {
        assert_eq!(remote(&e.d, req).await.unwrap_err(), "not_relative");
    }
    // The room's own folder with a plain path is fine.
    let r = remote(&e.d, file(&s(&other), "a.txt")).await;
    assert!(passed_the_gate(&r), "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_plain_nested_relative_path_is_not_refused_by_the_gate() {
    let (e, ws) = env_with_files();
    let inside_abs = s(&e.root.join("src").join("a.rs"));
    for p in ["src/a.rs", "src/new/b.rs", inside_abs.as_str()] {
        for req in [file(&ws, p), thread(&ws, p)] {
            let r = remote(&e.d, req).await;
            assert!(passed_the_gate(&r), "{p}: {r:?}");
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_and_reject_take_only_the_exact_key() {
    let (e, ws) = env_with_files();
    let inside_abs = s(&e.root.join("src").join("a.rs"));
    for p in [
        "src\\a.rs",
        "x\\..\\..\\up.txt",
        "../up.txt",
        inside_abs.as_str(),
        s(&e.outside.join("secret.txt")).as_str(),
    ] {
        for (what, req) in [("accept", accept(&ws, p)), ("reject", reject(&ws, p))] {
            let r = remote(&e.d, req).await;
            assert_eq!(r.unwrap_err(), "not_relative", "{what} {p}");
        }
    }
    for req in [accept(&ws, "src/a.rs"), reject(&ws, "src/a.rs")] {
        let r = remote(&e.d, req).await;
        assert!(passed_the_gate(&r), "{r:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_empty_thread_file_path_makes_no_review_claim() {
    let (e, ws) = env_with_files();
    let r = remote(&e.d, thread(&ws, "")).await;
    assert!(passed_the_gate(&r), "{r:?}");
    // The cwd claim stays.
    let r = remote(&e.d, thread(&s(&e.outside), "")).await;
    assert_eq!(r.unwrap_err(), "outside_remote_scope");
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_all_claims_only_the_cwd() {
    let (e, ws) = env_with_files();
    let all = |cwd: &str| {
        group(
            "review",
            "accept",
            json!({"roomId": "x", "cwd": cwd, "path": null, "hunks": [], "contentHash": null}),
        )
    };
    let r = remote(&e.d, all(&ws)).await;
    assert!(passed_the_gate(&r), "{r:?}");
    let r = remote(&e.d, all(&s(&e.outside))).await;
    assert_eq!(r.unwrap_err(), "outside_remote_scope");
}

#[tokio::test(flavor = "multi_thread")]
async fn dot_slash_is_refused_and_a_double_slash_is_what_relative_key_yields() {
    let (e, ws) = env_with_files();
    for req in [
        file(&ws, "./a"),
        thread(&ws, "./a"),
        accept(&ws, "./a"),
        reject(&ws, "./a"),
    ] {
        let r = remote(&e.d, req).await;
        assert_eq!(r.unwrap_err(), "not_relative");
    }
    // `relative_key` keeps the double slash, and `abs_path` resolves it to
    // the same file as `src/b`: the gate names what the handler names.
    assert_eq!(
        crate::review::relative_key(&ws, "src//b").as_deref(),
        Some("src//b")
    );
    for req in [file(&ws, "src//b"), accept(&ws, "src//b")] {
        let r = remote(&e.d, req).await;
        assert!(passed_the_gate(&r), "{r:?}");
    }
    let scope = super::RemoteScope::new(Some(&e.root), &[]);
    let a = scope.check_review(&ws, "src//b", true).unwrap();
    let b = scope
        .check_scoped(&s(&e.root.join("src").join("b")))
        .unwrap();
    assert_eq!(a, b);
}

// --- request_now ------------------------------------------------------------

fn now(e: &Env, v: Value) -> Response {
    InProcessLink::new(e.d.clone()).request_now_with(
        RequestContext::remote(None, "dev".into()),
        request(v),
        None,
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_request_now_of_a_non_yielding_path_request_is_gated_inline() {
    let e = env();
    let (o, ws) = (s(&e.outside), s(&e.root));
    let outside = [
        group("git", "watchStart", json!({"path": o, "skipIgnored": null})),
        group("git", "headWatchStart", json!({"path": o})),
        group(
            "git",
            "proposeWorktreePath",
            json!({"repoPath": o, "taskSlug": "t"}),
        ),
        group("review", "discoveryStart", json!({"roomId": "x", "cwd": o})),
        group(
            "resume",
            "claudeTranscriptStat",
            json!({"sessionId": "s", "cwd": o}),
        ),
    ];
    for req in outside {
        let r = now(&e, req.clone());
        assert_eq!(r.unwrap_err(), "outside_remote_scope", "{req}");
    }
    // Under the root: not "would yield", not a gate code.
    let inside = [
        group(
            "git",
            "proposeWorktreePath",
            json!({"repoPath": ws, "taskSlug": "t"}),
        ),
        group(
            "resume",
            "claudeTranscriptStat",
            json!({"sessionId": "s", "cwd": ws}),
        ),
    ];
    for req in inside {
        let r = now(&e, req.clone());
        assert!(passed_the_gate(&r), "{req}: {r:?}");
        assert!(
            r.as_ref().err().is_none_or(|c| !c.contains("would yield")),
            "{req}: {r:?}"
        );
    }
}
