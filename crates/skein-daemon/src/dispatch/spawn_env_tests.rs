//! Dispatcher tests for the spawn-environment group (#794).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::SpawnEnvRequest;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;
use crate::db::test_support::fresh_db;
use crate::harness_kind::HarnessKind;
use crate::transport::{DaemonLink, InProcessLink};

/// A dispatcher whose settings live in a fresh data dir.
fn dispatcher() -> (TempDir, TempDir, Dispatcher) {
    let (db_dir, db) = fresh_db();
    let data_dir = TempDir::new().unwrap();
    let d = test_dispatcher(db, data_dir.path());
    (db_dir, data_dir, d)
}

fn env(r: SpawnEnvRequest) -> Request {
    Request::SpawnEnv(r)
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_and_default_agents_round_trip_through_the_dispatcher() {
    let (_db, data_dir, d) = dispatcher();

    let loaded = json_of(d.dispatch(env(SpawnEnvRequest::SettingsLoad), None).await);
    assert!(loaded["settings"].is_object());
    assert_eq!(loaded["degraded"], Value::Null);
    assert!(loaded["settingsPath"].as_str().is_some());

    let set = json_of(
        d.dispatch(
            env(SpawnEnvRequest::DefaultAgentSet {
                kind: HarnessKind::Claude,
                agent: Some("reviewer".into()),
            }),
            None,
        )
        .await,
    );
    assert_eq!(set, json!({"claude": "reviewer"}));
    assert!(crate::spawn_settings::file_path(data_dir.path()).exists());

    let imported = json_of(
        d.dispatch(
            env(SpawnEnvRequest::DefaultAgentsImport {
                default_agents: [("opencode".to_owned(), "x".to_owned())].into(),
            }),
            None,
        )
        .await,
    );
    assert_eq!(imported["imported"], json!(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_settings_value_is_refused_like_a_bad_argument() {
    let (_db, _data, d) = dispatcher();
    let err = d
        .dispatch(
            env(SpawnEnvRequest::SettingsSave {
                settings: json!({"schema": "nope"}),
            }),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.starts_with("invalid args `settings` for command `spawn_settings_save`: "),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn list_harness_agents_answers_for_an_unsupported_kind() {
    let (_db, _data, d) = dispatcher();
    let cwd = TempDir::new().unwrap();
    let reply = json_of(
        d.dispatch(
            env(SpawnEnvRequest::ListHarnessAgents {
                kind: HarnessKind::Files,
                cwd: cwd.path().to_string_lossy().into_owned(),
                check: None,
            }),
            None,
        )
        .await,
    );
    assert!(reply.is_object());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sync_requests_complete_under_request_now() {
    let (_db, _data, d) = dispatcher();
    let link = InProcessLink::new(Arc::new(d));
    let now = |r| link.request_now(env(r), None);

    assert!(json_of(now(SpawnEnvRequest::SettingsLoad)).is_object());
    assert!(json_of(now(SpawnEnvRequest::Preview)).is_object());
    let status = json_of(now(SpawnEnvRequest::HarnessConfigStatus));
    assert_eq!(status["error"], "test");
    assert!(json_of(now(SpawnEnvRequest::DefaultShell)).is_array());
    assert!(json_of(now(SpawnEnvRequest::DefaultCwd)).is_string());
    // `Reprobe` is not run here: it resets the process-global login-shell
    // probe and starts a detached probe thread, and the pty env tests read
    // that same state. Its wire shape is covered by the proto round-trip.
}
