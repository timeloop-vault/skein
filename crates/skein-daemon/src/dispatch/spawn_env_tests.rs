//! Dispatcher tests for the spawn-environment group (#794).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{SpawnEnvRequest, WorkspacesRequest};
use skein_proto::rooms::Room;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::spawn_env::notify_signoff_changes;
use super::test_support::{test_dispatcher, test_dispatcher_with_root};
use super::{Dispatcher, RequestContext};
use crate::harness_kind::HarnessKind;
use crate::spawn_env::lookups::default_cwd_impl;
use crate::spawn_settings::{ProjectSettings, SpawnSettings};
use crate::transport::{DaemonLink, InProcessLink};

/// A dispatcher whose settings live in a fresh data dir.
fn dispatcher() -> (TempDir, Arc<Dispatcher>) {
    let data_dir = TempDir::new().unwrap();
    let d = test_dispatcher(data_dir.path());
    (data_dir, d)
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
    let (data_dir, d) = dispatcher();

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

// Called directly: a real save re-probes the process-global login shell.
#[tokio::test(flavor = "multi_thread")]
async fn a_changed_requirement_refreshes_only_the_open_rooms_it_affects() {
    let (_data, d) = dispatcher();
    let room = |id: &str, repo: &str, archived: Option<i64>| -> Room {
        serde_json::from_value(json!({
            "id": id, "name": id, "task": "", "status": "idle", "badge": 0,
            "harnesses": [], "activeHarnessId": "",
            "repoRoot": repo, "archived": archived,
        }))
        .unwrap()
    };
    d.rooms
        .fill(vec![
            room("open", "/p", None),
            room("archived", "/p", Some(1)),
            room("other", "/q", None),
        ])
        .unwrap();
    let before = SpawnSettings::default();
    let mut after = before.clone();
    after.projects.insert(
        "path:/p".to_owned(),
        ProjectSettings {
            signoff_required: Some(false),
            name: None,
        },
    );

    let seq = d.event_seq.current();
    notify_signoff_changes(&d, &before, &before);
    assert_eq!(d.event_seq.current(), seq);
    notify_signoff_changes(&d, &before, &after);
    assert_eq!(d.event_seq.current(), seq + 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_settings_value_is_refused_like_a_bad_argument() {
    let (_data, d) = dispatcher();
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
    let (_data, d) = dispatcher();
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
    let (_data, d) = dispatcher();
    let link = InProcessLink::new(d);
    let now = |r| link.request_now(env(r), None);

    assert!(json_of(now(SpawnEnvRequest::SettingsLoad)).is_object());
    assert!(json_of(now(SpawnEnvRequest::Preview)).is_object());
    let status = json_of(now(SpawnEnvRequest::HarnessConfigStatus));
    assert_eq!(
        status["error"],
        "resource directory unavailable: no bundle in tests"
    );
    assert!(json_of(now(SpawnEnvRequest::DefaultShell)).is_array());
    assert!(json_of(now(SpawnEnvRequest::DefaultCwd)).is_string());
    // `Reprobe` is not run here: it resets the process-global login-shell
    // probe and starts a detached probe thread, and the pty env tests read
    // that same state. Its wire shape is covered by the proto round-trip.
}

async fn default_cwd_as(d: &Arc<Dispatcher>, ctx: RequestContext) -> Response {
    d.dispatch_with(ctx, env(SpawnEnvRequest::DefaultCwd), None)
        .await
}

fn remote() -> RequestContext {
    RequestContext::remote(None, "dev1".to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_default_cwd_is_the_workspace_root() {
    let data = TempDir::new().unwrap();
    let root = TempDir::new().unwrap();
    let d = test_dispatcher_with_root(data.path(), root.path());
    let listed = json_of(
        d.dispatch_with(remote(), Request::Workspaces(WorkspacesRequest::List), None)
            .await,
    );
    assert!(listed["root"].is_string());
    let cwd = json_of(default_cwd_as(&d, remote()).await);
    assert_eq!(cwd, listed["root"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_default_cwd_is_refused_without_a_workspace_root() {
    let (_data, d) = dispatcher();
    let r = default_cwd_as(&d, remote()).await;
    assert_eq!(r.unwrap_err(), "no_workspace_root");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_default_cwd_stays_the_home_directory() {
    let (_data, d) = dispatcher();
    let without = json_of(default_cwd_as(&d, RequestContext::local(None)).await);
    assert_eq!(without, json!(default_cwd_impl()));

    let data = TempDir::new().unwrap();
    let root = TempDir::new().unwrap();
    let d = test_dispatcher_with_root(data.path(), root.path());
    let with = json_of(default_cwd_as(&d, RequestContext::local(None)).await);
    assert_eq!(with, json!(default_cwd_impl()));
}
