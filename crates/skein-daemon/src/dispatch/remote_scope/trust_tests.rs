//! The gate over the folder-trust requests (#1120): the harness's folder and
//! the folder a yes would cover must both be in the remote scope.

use std::path::Path;

use serde_json::json;
use skein_proto::Request;
use skein_proto::folder_trust::FolderTrustState;
use skein_proto::request::StructuredRequest;
use skein_proto::structured::{PermissionAnswer, QuestionAnswer};

use super::claims::{Claim, claims};
use crate::dispatch::structured_trust_tests::{Fx, accept, report, trust};

const TRUST_REFUSED: &str = "trust_out_of_scope: ";

fn init_repo(dir: &Path) -> git2::Repository {
    let repo = git2::Repository::init(dir).unwrap();
    {
        let sig = git2::Signature::now("t", "t@example.invalid").unwrap();
        let tree = repo.treebuilder(None).unwrap().write().unwrap();
        let tree = repo.find_tree(tree).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "init", &tree, &[])
            .unwrap();
    }
    repo
}

/// Both requests from a remote origin fail with `refusal`, though the accept
/// carries the token the local user was given, and nothing is stored.
async fn assert_remote_refused(fx: &Fx, refusal: &str) {
    let shown = report(fx.local(trust("hs")).await);
    assert_eq!(shown.state, FolderTrustState::Untrusted);
    for request in [trust("hs"), accept("hs", &shown.token)] {
        let err = fx.remote(request).await.unwrap_err();
        assert!(err.starts_with(refusal), "{refusal}: {err}");
    }
    assert_eq!(fx.rows(), []);
}

/// A linked worktree at `ws/wt` of a main checkout outside the root.
fn worktree_fixture() -> Fx {
    let fx = Fx::with_root("ws");
    let repo = init_repo(&fx.dir("main"));
    repo.worktree("wt", &fx.base.join("ws").join("wt"), None)
        .unwrap();
    fx
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_inside_the_root_passes_both() {
    let fx = Fx::with_root("ws");
    let proj = fx.dir("ws/proj");
    fx.seed(&proj, None);
    let shown = report(fx.remote(trust("hs")).await);
    assert_eq!(shown.state, FolderTrustState::Untrusted);
    // Past the gate: the handler stored the yes and tried to start.
    let err = fx.remote(accept("hs", &shown.token)).await.unwrap_err();
    assert!(err.starts_with("start_failed: "), "{err}");
    assert_eq!(fx.rows().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_harness_folder_outside_the_root_and_the_rooms_is_refused() {
    let fx = Fx::with_root("ws");
    let room = fx.dir("ws/room");
    let outside = fx.dir("outside");
    fx.seed(&room, Some(&outside));
    assert_remote_refused(&fx, "outside_remote_scope").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_worktree_whose_main_checkout_is_outside_is_refused() {
    let fx = worktree_fixture();
    fx.seed(&fx.base.join("ws").join("wt"), None);
    assert_remote_refused(&fx, TRUST_REFUSED).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subfolder_of_a_repository_rooted_above_the_root_is_refused() {
    let fx = Fx::with_root("repo/ws");
    init_repo(&fx.base.join("repo"));
    let proj = fx.dir("repo/ws/proj");
    fx.seed(&proj, None);
    assert_remote_refused(&fx, TRUST_REFUSED).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_room_in_a_repository_subfolder_does_not_cover_its_root() {
    let fx = Fx::with_root("ws");
    init_repo(&fx.dir("repo"));
    let sub = fx.dir("repo/sub");
    fx.seed(&sub, None);
    assert_remote_refused(&fx, TRUST_REFUSED).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_claim_follows_the_harness_folder_not_the_rooms() {
    // Room folder fine, harness folder's trust target outside: refused.
    let fx = worktree_fixture();
    let plain = fx.dir("ws/plain");
    let wt = fx.base.join("ws").join("wt");
    fx.seed(&plain, Some(&wt));
    assert_remote_refused(&fx, TRUST_REFUSED).await;

    // Room folder's target outside, harness folder fine: passes.
    let fx = worktree_fixture();
    let plain = fx.dir("ws/plain");
    fx.seed(&fx.base.join("ws").join("wt"), Some(&plain));
    let shown = report(fx.remote(trust("hs")).await);
    assert_eq!(shown.folder, plain.to_string_lossy().replace('\\', "/"));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_harness_is_refused_with_no_report() {
    let fx = Fx::with_root("ws");
    let proj = fx.dir("ws/proj");
    fx.seed(&proj, None);
    for request in [trust("ghost"), accept("ghost", "t")] {
        let err = fx.remote(request).await.unwrap_err();
        assert!(err.starts_with("unknown_harness: "), "{err}");
    }
    assert_eq!(fx.rows(), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_origin_is_not_gated() {
    let outside_folder = Fx::with_root("ws");
    let room = outside_folder.dir("ws/room");
    let outside = outside_folder.dir("outside");
    outside_folder.seed(&room, Some(&outside));

    let outside_target = worktree_fixture();
    outside_target.seed(&outside_target.base.join("ws").join("wt"), None);

    for fx in [outside_folder, outside_target] {
        let shown = report(fx.local(trust("hs")).await);
        assert_eq!(shown.state, FolderTrustState::Untrusted);
        let err = fx.local(accept("hs", &shown.token)).await.unwrap_err();
        assert!(err.starts_with("start_failed: "), "{err}");
        assert_eq!(fx.rows().len(), 1);
    }
}

/// The question pair (#1169) is gated like the permission pair: past the gate
/// even for a harness folder the trust requests refuse.
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_origin_may_list_and_answer_questions_whatever_the_folder() {
    let fx = Fx::with_root("ws");
    let room = fx.dir("ws/room");
    let outside = fx.dir("outside");
    fx.seed(&room, Some(&outside));

    let list = Request::Structured(StructuredRequest::Questions {
        harness_id: Some("hs".to_owned()),
    });
    let reply = fx.remote(list).await.unwrap();
    assert_eq!(reply, skein_proto::Reply::Json(json!([])));

    let answer = Request::Structured(StructuredRequest::QuestionAnswer {
        harness_id: "hs".to_owned(),
        question_id: "q_1".to_owned(),
        outcome: QuestionAnswer::Declined,
    });
    let err = fx.remote(answer).await.unwrap_err();
    assert_eq!(err, "unknown_request: no such pending question");
}

#[test]
fn only_the_trust_requests_claim_anything() {
    let h = || "hs".to_owned();
    let all = [
        StructuredRequest::Permissions { harness_id: h() },
        StructuredRequest::PermissionAnswer {
            harness_id: h(),
            request_id: json!(1),
            outcome: PermissionAnswer::Cancelled,
        },
        StructuredRequest::Questions {
            harness_id: Some(h()),
        },
        StructuredRequest::Questions { harness_id: None },
        StructuredRequest::QuestionAnswer {
            harness_id: h(),
            question_id: h(),
            outcome: QuestionAnswer::Declined,
        },
        StructuredRequest::CancelTurn { harness_id: h() },
        StructuredRequest::SetConfigOption {
            harness_id: h(),
            config_id: "mode".to_owned(),
            value: "default".to_owned(),
        },
        StructuredRequest::Attach { harness_id: h() },
        StructuredRequest::Detach {
            harness_id: h(),
            attach_id: 1,
        },
        StructuredRequest::FolderTrust { harness_id: h() },
        StructuredRequest::FolderTrustAccept {
            harness_id: h(),
            token: "t".to_owned(),
        },
        StructuredRequest::TrustedFolders,
        StructuredRequest::TrustedFolderRemove { key: h() },
    ];
    for request in all {
        // No wildcard: a new variant has to be added to the table.
        let expected = match &request {
            StructuredRequest::FolderTrust { .. } | StructuredRequest::FolderTrustAccept { .. } => {
                vec![Claim::HarnessFolder(h())]
            }
            StructuredRequest::Permissions { .. }
            | StructuredRequest::PermissionAnswer { .. }
            | StructuredRequest::Questions { .. }
            | StructuredRequest::QuestionAnswer { .. }
            | StructuredRequest::CancelTurn { .. }
            | StructuredRequest::SetConfigOption { .. }
            | StructuredRequest::Attach { .. }
            | StructuredRequest::Detach { .. }
            | StructuredRequest::TrustedFolders
            | StructuredRequest::TrustedFolderRemove { .. } => vec![],
        };
        let name = request.name();
        assert_eq!(
            claims(&Request::Structured(request)).unwrap(),
            expected,
            "{name}"
        );
    }
}
