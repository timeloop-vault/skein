//! A peer daemon is refused every request group but `peer` (#1108), one test
//! per group, through the dispatcher. The `accept` group answers it
//! `local_only` (#1208).

use std::sync::Arc;

use serde_json::json;
use skein_proto::Request;
use skein_proto::harness_kind::HarnessKind;
use skein_proto::request::*;
use skein_proto::structured::{PermissionAnswer, QuestionAnswer};
use skein_proto::telemetry::{TelemetryGroupBy, TelemetryScope, TelemetryWindow};
use tempfile::TempDir;

use crate::dispatch::test_support::test_dispatcher;
use crate::dispatch::{ClientStream, Dispatcher, RequestContext};
use crate::pty::PtyEvent;
use crate::stream_sink::StreamSink;
use crate::transport::{DaemonLink, InProcessLink};

const PEER: &str = "bbbbbbbb-2222-2222-2222-222222222222";

fn s(v: &str) -> String {
    v.to_owned()
}

fn peer_ctx() -> RequestContext {
    RequestContext::peer(Some(1), s(PEER), Some(s("cred")))
}

fn setup() -> (TempDir, Arc<Dispatcher>) {
    let data = TempDir::new().unwrap();
    let d = test_dispatcher(data.path());
    (data, d)
}

async fn assert_refused(d: &Arc<Dispatcher>, requests: Vec<Request>) {
    assert!(!requests.is_empty());
    for request in requests {
        let name = request.name();
        let r = d.dispatch_with(peer_ctx(), request, None).await;
        assert_eq!(r, Err(s("peer_scope")), "{name}");
    }
}

macro_rules! refused {
    ($test:ident, $group:ident, $($request:expr),+ $(,)?) => {
        #[tokio::test(flavor = "multi_thread")]
        async fn $test() {
            let (_data, d) = setup();
            assert_refused(&d, vec![$(Request::$group($request)),+]).await;
        }
    };
}

refused!(
    git_is_refused,
    Git,
    GitRequest::Status { path: s("/p") },
    GitRequest::AddWorktree {
        repo_path: s("/p"),
        branch: s("b"),
        base_branch: s("main"),
        worktree_path: s("/q"),
    },
);
refused!(
    spawn_env_is_refused,
    SpawnEnv,
    SpawnEnvRequest::SettingsLoad,
    SpawnEnvRequest::SettingsSave {
        settings: json!({})
    },
    SpawnEnvRequest::DefaultCwd,
);
refused!(
    resume_is_refused,
    Resume,
    ResumeRequest::ClaudeSessionExists { id: s("x") }
);
refused!(
    hermes_profile_is_refused,
    HermesProfile,
    HermesProfileRequest::ListProfiles
);
refused!(
    harness_argv_is_refused,
    HarnessArgv,
    HarnessArgvRequest::FreshCmd { input: json!({}) }
);
refused!(
    review_surface_is_refused,
    ReviewSurface,
    ReviewSurfaceRequest::SetSignoff {
        room_id: s("r"),
        cwd: s("/p"),
        approved: true,
        note: None,
    },
);
refused!(
    review_is_refused,
    Review,
    ReviewRequest::Pending {
        room_id: s("r"),
        cwd: s("/p"),
    }
);
refused!(phase_is_refused, Phase, PhaseRequest::Snapshot);
refused!(
    delivery_is_refused,
    Delivery,
    DeliveryRequest::SendPrompt {
        harness_id: s("h"),
        body: s("hi"),
        images: Vec::new(),
    }
);
refused!(
    runner_is_refused,
    Runner,
    RunnerRequest::Stop { harness_id: s("h") }
);
refused!(
    pty_is_refused,
    Pty,
    PtyRequest::Write {
        id: s("h"),
        data: s("x"),
        attach_id: None,
    }
);
refused!(
    harness_events_is_refused,
    HarnessEvents,
    HarnessEventsRequest::ClaudeDetach { harness_id: s("h") }
);
refused!(
    hermes_actions_is_refused,
    HermesActions,
    HermesActionsRequest::TurnEnd { harness_id: s("h") }
);
refused!(
    harness_log_is_refused,
    HarnessLog,
    HarnessLogRequest::ContextSizes {
        harness_ids: vec![s("h")]
    }
);
refused!(
    agent_api_is_refused,
    AgentApi,
    AgentApiRequest::MailUnread {
        room_id: s("r"),
        harness_id: s("h"),
    }
);
refused!(
    design_is_refused,
    Design,
    DesignRequest::PreviewBase { room_id: s("r") }
);
refused!(plan_usage_is_refused, PlanUsage, PlanUsageRequest::Snapshot);
refused!(
    structured_is_refused,
    Structured,
    StructuredRequest::PermissionAnswer {
        harness_id: s("h"),
        request_id: json!(1),
        outcome: PermissionAnswer::Cancelled,
    },
    StructuredRequest::Questions {
        harness_id: Some(s("h")),
    },
    StructuredRequest::Questions { harness_id: None },
    StructuredRequest::QuestionAnswer {
        harness_id: s("h"),
        question_id: s("q"),
        outcome: QuestionAnswer::Declined,
    },
);
refused!(workspaces_is_refused, Workspaces, WorkspacesRequest::List);
refused!(
    telemetry_is_refused,
    Telemetry,
    TelemetryRequest::Rollup {
        scope: TelemetryScope::AllRooms,
        window: TelemetryWindow::All,
        group_by: TelemetryGroupBy::Room,
    }
);

#[tokio::test(flavor = "multi_thread")]
async fn rooms_is_refused_and_nothing_is_loaded() {
    let (_data, d) = setup();
    let requests = vec![
        Request::Rooms(RoomsRequest::Load),
        Request::Rooms(RoomsRequest::List),
        Request::Rooms(RoomsRequest::Execute {
            client_id: s("c"),
            commands: vec![],
        }),
    ];
    assert_refused(&d, requests).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn fs_is_refused_and_writes_nothing() {
    let (data, d) = setup();
    let file = data.path().join("f.txt");
    std::fs::write(&file, "before").unwrap();
    let write = Request::Fs(FsRequest::WriteFileText {
        path: file.to_string_lossy().into_owned(),
        content: s("after"),
        expected_mtime_ms: 0,
    });
    assert_refused(&d, vec![write]).await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "before");
}

#[tokio::test(flavor = "multi_thread")]
async fn todos_is_refused_and_saves_nothing() {
    let (_data, d) = setup();
    let save = Request::Todos(TodosRequest::Save {
        todos: vec![json!({"id": "t"})],
    });
    let before = d.dispatch(Request::Todos(TodosRequest::Load), None).await;
    assert_refused(&d, vec![save, Request::Todos(TodosRequest::Load)]).await;
    let after = d.dispatch(Request::Todos(TodosRequest::Load), None).await;
    assert_eq!(before, after);
}

#[tokio::test(flavor = "multi_thread")]
async fn daemon_is_refused_and_does_not_stop() {
    let (_data, d) = setup();
    let _listener = d.lifecycle.listen();
    let requests = vec![
        Request::Daemon(DaemonRequest::Stop),
        Request::Daemon(DaemonRequest::Status),
    ];
    assert_refused(&d, requests).await;
    assert!(!d.lifecycle.is_stopping());
}

#[tokio::test(flavor = "multi_thread")]
async fn devices_is_refused_and_revokes_nothing() {
    let (_data, d) = setup();
    let now = crate::review::now_ms();
    let opened = d.devices.open_pairing(None, None, now).unwrap();
    let device = d.devices.redeem(opened.code.expose(), None, now).unwrap();
    let revoke = Request::Devices(DevicesRequest::Revoke {
        device_id: device.device_id,
    });
    assert_refused(&d, vec![revoke, Request::Devices(DevicesRequest::List)]).await;
    assert_eq!(d.devices.list().unwrap()[0].revoked_ms, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn accept_is_local_only_for_a_peer() {
    let (_data, d) = setup();
    let requests = [
        Request::Accept(AcceptRequest::Status),
        Request::Accept(AcceptRequest::LocalInfo),
        Request::Accept(AcceptRequest::Set {
            enabled: Some(true),
            address: Some(s("127.0.0.1")),
            port: None,
            workspace_root: None,
        }),
    ];
    for request in requests {
        let name = request.name();
        let r = d.dispatch_with(peer_ctx(), request, None).await;
        assert_eq!(r, Err(s("local_only")), "{name}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn peers_is_refused_and_changes_nothing() {
    let (_data, d) = setup();
    let now = crate::review::now_ms();
    let own = d.identity.daemon_id.clone();
    d.devices.mint_peer(&own, PEER, "a", None, now).unwrap();
    let other = "cccccccc-3333-3333-3333-333333333333";
    let requests = vec![
        Request::Peers(PeersRequest::Mint {
            peer_daemon_id: s(other),
            name: s("x"),
        }),
        Request::Peers(PeersRequest::SetRooms {
            daemon_id: s(PEER),
            allowed: true,
        }),
        Request::Peers(PeersRequest::List),
    ];
    assert_refused(&d, requests).await;
    let peers = d.devices.list_peers(now).unwrap();
    assert_eq!(peers.len(), 1);
    assert!(!peers[0].0.rooms_allowed);
}

struct PtySink;

impl StreamSink<PtyEvent> for PtySink {
    fn send(&self, _item: PtyEvent) -> Result<(), String> {
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_request_that_needs_a_stream_is_refused_with_one_passed() {
    let (_data, d) = setup();
    let attach = Request::Runner(RunnerRequest::EnsureRunning {
        room_id: s("r"),
        harness_id: s("h"),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
    });
    let stream = ClientStream::Pty(Box::new(PtySink));
    let r = d.dispatch_with(peer_ctx(), attach, Some(stream)).await;
    assert_eq!(r, Err(s("peer_scope")));
}

/// The scope refusal comes before "would yield", which would invite a retry.
#[tokio::test(flavor = "multi_thread")]
async fn the_now_path_refuses_by_origin_first() {
    let (_data, d) = setup();
    let link = InProcessLink::new(Arc::clone(&d));
    let yielding = Request::SpawnEnv(SpawnEnvRequest::ListHarnessAgents {
        kind: HarnessKind::Claude,
        cwd: s("/p"),
        check: None,
    });
    assert!(Dispatcher::yields(&yielding));
    let r = link.request_now_with(peer_ctx(), yielding, None);
    assert_eq!(r, Err(s("peer_scope")));
    let peer = Request::Peer(PeerRequest::ListRooms {});
    assert!(Dispatcher::yields(&peer));
    let r = link.request_now(peer, None);
    assert_eq!(r, Err(s("peer_only")));
}
