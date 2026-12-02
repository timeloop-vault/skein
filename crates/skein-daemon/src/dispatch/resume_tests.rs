//! Dispatcher tests for the resume, Hermes profile and argv groups (#794).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{HarnessArgvRequest, HermesProfileRequest, ResumeRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;
use crate::db::test_support::fresh_db;
use crate::transport::{DaemonLink, InProcessLink};

fn dispatcher() -> (TempDir, Dispatcher) {
    let (dir, db) = fresh_db();
    let d = test_dispatcher(db, dir.path());
    (dir, d)
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn resume_requests_answer_through_the_dispatcher() {
    let (_dir, d) = dispatcher();
    let claim = json_of(
        d.dispatch(
            Request::Resume(ResumeRequest::HermesClaimSession {
                cwd: "c".into(),
                harness_id: "h".into(),
                pending: vec![],
                claimed: vec![],
                local_minus_utc_minutes: 0,
                // An invalid profile name: no db to read, so no claim.
                profile: Some("../x".into()),
            }),
            None,
        )
        .await,
    );
    assert_eq!(claim, Value::Null);
    let exists = json_of(
        d.dispatch(
            Request::Resume(ResumeRequest::HermesSessionExists {
                id: "s".into(),
                profile: Some("../x".into()),
            }),
            None,
        )
        .await,
    );
    // "Can't tell" reads as true.
    assert_eq!(exists, json!(true));
}

#[tokio::test(flavor = "multi_thread")]
async fn claude_transcript_stat_completes_under_request_now() {
    let (_dir, d) = dispatcher();
    let link = InProcessLink::new(Arc::new(d));
    let err = link
        .request_now(
            Request::Resume(ResumeRequest::ClaudeTranscriptStat {
                session_id: "a/b".into(),
                cwd: "c".into(),
            }),
            None,
        )
        .unwrap_err();
    assert_eq!(err, "invalid session id");
    // A well-formed id for a session that cannot exist answers null (or an
    // error text), never "would yield".
    let ok = link.request_now(
        Request::Resume(ResumeRequest::ClaudeTranscriptStat {
            session_id: "00000000-no-such-session".into(),
            cwd: "c".into(),
        }),
        None,
    );
    assert_eq!(json_of(ok), Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn hermes_profile_requests_answer_through_the_dispatcher() {
    let (_dir, d) = dispatcher();
    let listing = json_of(
        d.dispatch(
            Request::HermesProfile(HermesProfileRequest::ListProfiles),
            None,
        )
        .await,
    );
    assert!(listing["profiles"].is_array());
    let err = d
        .dispatch(
            Request::HermesProfile(HermesProfileRequest::EntryPreview {
                // Read-only, and an invalid name is refused before any file is read.
                profile: "../x".into(),
            }),
            None,
        )
        .await;
    assert!(err.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn argv_requests_build_and_refuse_a_bad_input() {
    let (_dir, d) = dispatcher();
    let out = json_of(
        d.dispatch(
            Request::HarnessArgv(HarnessArgvRequest::RoomsResumeCmds {
                input: json!({"rooms": []}),
            }),
            None,
        )
        .await,
    );
    assert!(out.is_object());
    let err = d
        .dispatch(
            Request::HarnessArgv(HarnessArgvRequest::FreshCmd {
                input: json!({"kind": "nope"}),
            }),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.starts_with("invalid args `input` for command `harness_fresh_cmd`: "),
        "{err}"
    );
    let fresh = json_of(
        d.dispatch(
            Request::HarnessArgv(HarnessArgvRequest::FreshCmd {
                input: json!({"kind": "claude"}),
            }),
            None,
        )
        .await,
    );
    assert!(fresh.is_object());
}
