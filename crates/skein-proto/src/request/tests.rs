use serde_json::json;

use super::*;
use crate::telemetry::{TelemetryGroupBy, TelemetryScope, TelemetryWindow};

fn round_trip(r: &Request) -> serde_json::Value {
    let v = serde_json::to_value(r).unwrap();
    let back: Request = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), v);
    v
}

#[test]
fn unit_requests_pin_the_wire_tag_shape() {
    assert_eq!(
        round_trip(&Request::Rooms(RoomsRequest::Load)),
        json!({"group": "rooms", "request": {"type": "load"}})
    );
    assert_eq!(
        round_trip(&Request::Rooms(RoomsRequest::Flush)),
        json!({"group": "rooms", "request": {"type": "flush"}})
    );
    assert_eq!(
        round_trip(&Request::Rooms(RoomsRequest::List)),
        json!({"group": "rooms", "request": {"type": "list"}})
    );
}

#[test]
fn field_requests_use_camel_case_fields() {
    let v = round_trip(&Request::Rooms(RoomsRequest::Execute {
        client_id: "c1".into(),
        commands: vec![],
    }));
    assert_eq!(
        v,
        json!({"group": "rooms", "request": {"type": "execute", "clientId": "c1", "commands": []}})
    );
}

#[test]
fn the_removed_rooms_apply_request_no_longer_parses() {
    let old = json!({"group": "rooms", "request": {"type": "apply", "clientId": "c1",
        "mutations": []}});
    let err = serde_json::from_value::<Request>(old)
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown variant"), "{err}");
}

#[test]
fn reply_round_trips() {
    for r in [Reply::Json(json!({"a": 1})), Reply::Bytes(vec![1, 2, 3])] {
        let back: Reply = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}

#[test]
fn git_requests_round_trip_with_camel_case_fields() {
    let v = round_trip(&Request::Git(GitRequest::AddWorktree {
        repo_path: "r".into(),
        branch: "b".into(),
        base_branch: "main".into(),
        worktree_path: "w".into(),
    }));
    assert_eq!(
        v,
        json!({"group": "git", "request": {"type": "addWorktree", "repoPath": "r",
            "branch": "b", "baseBranch": "main", "worktreePath": "w"}})
    );
    let watch = round_trip(&Request::Git(GitRequest::WatchStart {
        path: "p".into(),
        skip_ignored: None,
    }));
    assert_eq!(watch["request"]["skipIgnored"], serde_json::Value::Null);
    let req = Request::Git(GitRequest::WatchStop { id: "x".into() });
    round_trip(&req);
    assert_eq!(req.name(), "git.watchStop");
}

#[test]
fn fs_requests_round_trip_with_camel_case_fields() {
    let req = Request::Fs(FsRequest::WriteFileText {
        path: "p".into(),
        content: "c".into(),
        expected_mtime_ms: -5,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "fs", "request": {"type": "writeFileText", "path": "p",
            "content": "c", "expectedMtimeMs": -5}})
    );
    assert_eq!(req.name(), "fs.writeFileText");
    round_trip(&Request::Fs(FsRequest::ReadImageBytes { path: "p".into() }));
}

#[test]
fn fs_path_requests_round_trip_with_camel_case_names() {
    let req = Request::Fs(FsRequest::ResolvePaths {
        cwd: "c".into(),
        candidates: vec!["a".into(), "b".into()],
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "fs", "request": {"type": "resolvePaths", "cwd": "c",
            "candidates": ["a", "b"]}})
    );
    assert_eq!(req.name(), "fs.resolvePaths");
    let req = Request::Fs(FsRequest::PathInRoom {
        root: "r".into(),
        path: "p".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "fs", "request": {"type": "pathInRoom", "root": "r", "path": "p"}})
    );
    assert_eq!(req.name(), "fs.pathInRoom");
}

#[test]
fn spawn_env_requests_round_trip_with_camel_case_fields() {
    let req = Request::SpawnEnv(SpawnEnvRequest::ListHarnessAgents {
        kind: crate::harness_kind::HarnessKind::Claude,
        cwd: "c".into(),
        check: None,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "spawnEnv", "request": {"type": "listHarnessAgents",
            "kind": "claude", "cwd": "c", "check": null}})
    );
    assert_eq!(req.name(), "spawnEnv.listHarnessAgents");
    assert_eq!(
        round_trip(&Request::SpawnEnv(SpawnEnvRequest::SettingsLoad)),
        json!({"group": "spawnEnv", "request": {"type": "settingsLoad"}})
    );
    let import = Request::SpawnEnv(SpawnEnvRequest::DefaultAgentsImport {
        default_agents: [("claude".to_owned(), "a".to_owned())].into(),
    });
    assert_eq!(
        round_trip(&import)["request"]["defaultAgents"],
        json!({"claude": "a"})
    );
    round_trip(&Request::SpawnEnv(SpawnEnvRequest::Reprobe));
    round_trip(&Request::SpawnEnv(SpawnEnvRequest::SettingsSave {
        settings: json!({"x": 1}),
    }));
}

#[test]
fn resume_requests_round_trip_with_camel_case_fields() {
    let req = Request::Resume(ResumeRequest::HermesClaimSession {
        cwd: "c".into(),
        harness_id: "h".into(),
        pending: vec![crate::resume::PendingDto {
            harness_id: "h".into(),
            spawned_at_ms: 7,
        }],
        claimed: vec!["s".into()],
        local_minus_utc_minutes: 60,
        profile: None,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "resume", "request": {"type": "hermesClaimSession", "cwd": "c",
            "harnessId": "h", "pending": [{"harnessId": "h", "spawnedAtMs": 7}],
            "claimed": ["s"], "localMinusUtcMinutes": 60, "profile": null}})
    );
    assert_eq!(req.name(), "resume.hermesClaimSession");
    let stat = Request::Resume(ResumeRequest::ClaudeTranscriptStat {
        session_id: "s".into(),
        cwd: "c".into(),
    });
    assert_eq!(round_trip(&stat)["request"]["sessionId"], "s");
    round_trip(&Request::Resume(ResumeRequest::OpencodeSessionExists {
        id: "i".into(),
        v2: Some(true),
    }));
}

#[test]
fn hermes_profile_requests_round_trip() {
    let req = Request::HermesProfile(HermesProfileRequest::EntryPreview {
        profile: "p".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "hermesProfile", "request": {"type": "entryPreview", "profile": "p"}})
    );
    assert_eq!(req.name(), "hermesProfile.entryPreview");
    round_trip(&Request::HermesProfile(HermesProfileRequest::ListProfiles));
    round_trip(&Request::HermesProfile(HermesProfileRequest::Inject {
        profile: "p".into(),
    }));
}

#[test]
fn review_requests_round_trip_with_camel_case_fields() {
    let req = Request::Review(ReviewRequest::Accept {
        room_id: "r".into(),
        cwd: "c".into(),
        path: None,
        hunks: json!([]),
        content_hash: Some("9".into()),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "review", "request": {"type": "accept", "roomId": "r", "cwd": "c",
            "path": null, "hunks": [], "contentHash": "9"}})
    );
    assert_eq!(req.name(), "review.accept");
    let reject = Request::Review(ReviewRequest::Reject {
        room_id: "r".into(),
        cwd: "c".into(),
        path: "a.txt".into(),
        hunks: json!([]),
        content_hash: None,
    });
    assert_eq!(round_trip(&reject)["request"]["type"], "reject");
    let pending = Request::Review(ReviewRequest::Pending {
        room_id: "r".into(),
        cwd: "c".into(),
    });
    assert_eq!(pending.name(), "review.pending");
    round_trip(&pending);
    let start = Request::Review(ReviewRequest::DiscoveryStart {
        room_id: "r".into(),
        cwd: "c".into(),
    });
    assert_eq!(start.name(), "review.discoveryStart");
    round_trip(&start);
}

#[test]
fn review_surface_requests_round_trip_with_camel_case_fields() {
    let req = Request::ReviewSurface(ReviewSurfaceRequest::MarkViewed {
        room_id: "r".into(),
        path: "p".into(),
        content_hash: "h".into(),
        viewed: true,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "reviewSurface", "request": {"type": "markViewed", "roomId": "r",
            "path": "p", "contentHash": "h", "viewed": true}})
    );
    assert_eq!(req.name(), "reviewSurface.markViewed");
    let scope = Request::ReviewSurface(ReviewSurfaceRequest::Scope {
        room_id: "r".into(),
        cwd: "c".into(),
        scope: Some(json!("pending")),
        commit_sha: None,
    });
    let v = round_trip(&scope);
    assert_eq!(v["request"]["scope"], "pending");
    assert_eq!(v["request"]["commitSha"], serde_json::Value::Null);
    let absent: Request = serde_json::from_value(json!({
        "group": "reviewSurface",
        "request": {"type": "scope", "roomId": "r", "cwd": "c"}
    }))
    .unwrap();
    assert_eq!(absent.name(), "reviewSurface.scope");
    round_trip(&Request::ReviewSurface(ReviewSurfaceRequest::SetSignoff {
        room_id: "r".into(),
        cwd: "c".into(),
        approved: true,
        note: Some("n".into()),
    }));
}

#[test]
fn phase_requests_round_trip() {
    let req = Request::Phase(PhaseRequest::Input {
        harness_id: "h".into(),
        input: json!({"kind": "startFailed"}),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "phase", "request": {"type": "input", "harnessId": "h",
            "input": {"kind": "startFailed"}}})
    );
    assert_eq!(req.name(), "phase.input");
    assert_eq!(
        round_trip(&Request::Phase(PhaseRequest::Snapshot)),
        json!({"group": "phase", "request": {"type": "snapshot"}})
    );
}

#[test]
fn plan_usage_requests_round_trip() {
    let req = Request::PlanUsage(PlanUsageRequest::Snapshot);
    assert_eq!(
        round_trip(&req),
        json!({"group": "planUsage", "request": {"type": "snapshot"}})
    );
    assert_eq!(req.name(), "planUsage.snapshot");
}

#[test]
fn workspaces_requests_round_trip() {
    let req = Request::Workspaces(WorkspacesRequest::List);
    assert_eq!(
        round_trip(&req),
        json!({"group": "workspaces", "request": {"type": "list"}})
    );
    assert_eq!(req.name(), "workspaces.list");
    let req = Request::Workspaces(WorkspacesRequest::Browse { path: "/ws".into() });
    assert_eq!(
        round_trip(&req),
        json!({"group": "workspaces", "request": {"type": "browse", "path": "/ws"}})
    );
    assert_eq!(req.name(), "workspaces.browse");
}

#[test]
fn devices_requests_round_trip() {
    let req = Request::Devices(DevicesRequest::OpenPairing {
        name: None,
        expires_in_secs: None,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "devices", "request": {"type": "openPairing"}})
    );
    assert_eq!(req.name(), "devices.openPairing");
    let req = Request::Devices(DevicesRequest::OpenPairing {
        name: Some("phone".into()),
        expires_in_secs: Some(3600),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "devices", "request": {"type": "openPairing",
            "name": "phone", "expiresInSecs": 3600}})
    );
    let req = Request::Devices(DevicesRequest::List);
    assert_eq!(
        round_trip(&req),
        json!({"group": "devices", "request": {"type": "list"}})
    );
    assert_eq!(req.name(), "devices.list");
    let req = Request::Devices(DevicesRequest::Revoke {
        device_id: "d1".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "devices", "request": {"type": "revoke", "deviceId": "d1"}})
    );
    assert_eq!(req.name(), "devices.revoke");
}

#[test]
fn accept_requests_round_trip() {
    let req = Request::Accept(AcceptRequest::Status);
    assert_eq!(
        round_trip(&req),
        json!({"group": "accept", "request": {"type": "status"}})
    );
    assert_eq!(req.name(), "accept.status");
    let req = Request::Accept(AcceptRequest::LocalInfo);
    assert_eq!(
        round_trip(&req),
        json!({"group": "accept", "request": {"type": "localInfo"}})
    );
    assert_eq!(req.name(), "accept.localInfo");
    let req = Request::Accept(AcceptRequest::Set {
        enabled: None,
        address: None,
        port: None,
        workspace_root: None,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "accept", "request": {"type": "set"}})
    );
    assert_eq!(req.name(), "accept.set");
    let req = Request::Accept(AcceptRequest::Set {
        enabled: Some(true),
        address: Some("10.0.0.2".into()),
        port: Some(7443),
        workspace_root: Some(String::new()),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "accept", "request": {"type": "set", "enabled": true,
            "address": "10.0.0.2", "port": 7443, "workspaceRoot": ""}})
    );
}

#[test]
fn delivery_requests_round_trip_with_camel_case_fields() {
    let req = Request::Delivery(DeliveryRequest::GateCheck {
        harness_id: "h".into(),
        body: None,
        mode: json!("insert"),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "delivery", "request": {"type": "gateCheck", "harnessId": "h",
            "body": null, "mode": "insert"}})
    );
    assert_eq!(req.name(), "delivery.gateCheck");
    let facts = Request::Delivery(DeliveryRequest::ClientFacts {
        harness_id: "h".into(),
        draft: json!({"held": true}),
        user_input_seq: 3,
        report: 4,
    });
    let v = round_trip(&facts);
    assert_eq!(v["request"]["userInputSeq"], 3);
    assert_eq!(facts.name(), "delivery.clientFacts");
    // A text prompt's form carries no `images` (#1170).
    assert_eq!(
        round_trip(&Request::Delivery(DeliveryRequest::SendPrompt {
            harness_id: "h".into(),
            body: "b".into(),
            images: Vec::new(),
        })),
        json!({"group": "delivery", "request": {"type": "sendPrompt", "harnessId": "h",
            "body": "b"}})
    );
    let image = PromptImage {
        mime_type: "image/png".into(),
        data: "QUJD".into(),
    };
    assert_eq!(
        format!("{image:?}"),
        r#"PromptImage { mime_type: "image/png", data_len: 4 }"#
    );
    assert_eq!(
        round_trip(&Request::Delivery(DeliveryRequest::SendPrompt {
            harness_id: "h".into(),
            body: String::new(),
            images: vec![image],
        })),
        json!({"group": "delivery", "request": {"type": "sendPrompt", "harnessId": "h",
            "body": "", "images": [{"mimeType": "image/png", "data": "QUJD"}]}})
    );
    round_trip(&Request::Delivery(DeliveryRequest::MailDeliverNow {
        harness_id: "h".into(),
    }));
    assert_eq!(
        round_trip(&Request::Delivery(DeliveryRequest::MailHeldSnapshot)),
        json!({"group": "delivery", "request": {"type": "mailHeldSnapshot"}})
    );
}

#[test]
fn runner_requests_round_trip_with_camel_case_fields() {
    let req = Request::Runner(RunnerRequest::EnsureRunning {
        room_id: "r".into(),
        harness_id: "h".into(),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: Some(vec!["claude".into()]),
        expect_launch: Some(crate::rooms::LaunchMode::Shell {
            argv: vec!["sh".into()],
        }),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "runner", "request": {"type": "ensureRunning", "roomId": "r",
            "harnessId": "h", "rows": 24, "cols": 80, "envProfile": null,
            "expectCmd": ["claude"], "expectLaunch": {"mode": "shell", "argv": ["sh"]}}})
    );
    assert_eq!(req.name(), "runner.ensureRunning");
    round_trip(&Request::Runner(RunnerRequest::Stop {
        harness_id: "h".into(),
    }));
    let report = Request::Runner(RunnerRequest::SessionReport {
        room_id: "r".into(),
        harness_id: "h".into(),
        report: json!({"kind": "clear"}),
    });
    assert_eq!(round_trip(&report)["request"]["harnessId"], "h");
    assert_eq!(report.name(), "runner.sessionReport");
    let detach = Request::Runner(RunnerRequest::Detach {
        harness_id: "h".into(),
        attach_id: Some(3),
    });
    assert_eq!(round_trip(&detach)["request"]["attachId"], 3);
    assert_eq!(detach.name(), "runner.detach");
}

#[test]
fn pty_requests_round_trip_with_camel_case_fields() {
    let req = Request::Pty(PtyRequest::Write {
        id: "p".into(),
        data: "ls\r".into(),
        attach_id: None,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "pty", "request": {"type": "write", "id": "p",
            "data": "ls\r", "attachId": null}})
    );
    assert_eq!(req.name(), "pty.write");
    let resize = Request::Pty(PtyRequest::Resize {
        id: "p".into(),
        rows: 30,
        cols: 100,
        attach_id: Some(2),
    });
    assert_eq!(round_trip(&resize)["request"]["attachId"], 2);
    assert_eq!(resize.name(), "pty.resize");
    let redraw = Request::Pty(PtyRequest::RequestRedraw {
        id: "p".into(),
        attach_id: 9,
    });
    assert_eq!(round_trip(&redraw)["request"]["attachId"], 9);
    assert_eq!(redraw.name(), "pty.requestRedraw");
    let scan = Request::Pty(PtyRequest::ScanOpencode { id: "p".into() });
    round_trip(&scan);
    assert_eq!(scan.name(), "pty.scanOpencode");
}

#[test]
fn harness_events_requests_round_trip_with_camel_case_fields() {
    let claude = Request::HarnessEvents(HarnessEventsRequest::ClaudeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        session_id: "s".into(),
        cwd: "/w".into(),
        fresh_process: true,
    });
    assert_eq!(
        round_trip(&claude),
        json!({"group": "harnessEvents", "request": {"type": "claudeAttach",
            "harnessId": "h", "roomId": "r", "sessionId": "s", "cwd": "/w",
            "freshProcess": true}})
    );
    assert_eq!(claude.name(), "harnessEvents.claudeAttach");
    let opencode = Request::HarnessEvents(HarnessEventsRequest::OpencodeAttach {
        harness_id: "h".into(),
        room_id: "r".into(),
        cwd: "/w".into(),
        port: 4096,
        session_id: None,
        sidecar_generation: Some(2),
    });
    let v = round_trip(&opencode);
    assert_eq!(v["request"]["sidecarGeneration"], 2);
    assert_eq!(v["request"]["sessionId"], serde_json::Value::Null);
    assert_eq!(opencode.name(), "harnessEvents.opencodeAttach");
    for (request, name) in [
        (
            HarnessEventsRequest::ClaudeDetach {
                harness_id: "h".into(),
            },
            "harnessEvents.claudeDetach",
        ),
        (
            HarnessEventsRequest::ClaudeReattach {
                harness_id: "h".into(),
            },
            "harnessEvents.claudeReattach",
        ),
        (
            HarnessEventsRequest::OpencodeDetach {
                harness_id: "h".into(),
            },
            "harnessEvents.opencodeDetach",
        ),
    ] {
        let req = Request::HarnessEvents(request);
        assert_eq!(round_trip(&req)["request"]["harnessId"], "h");
        assert_eq!(req.name(), name);
    }
}

#[test]
fn hermes_actions_requests_round_trip_with_camel_case_fields() {
    let attach = Request::HermesActions(HermesActionsRequest::Attach {
        harness_id: "h".into(),
        room_id: "r".into(),
        session_id: "s".into(),
        hermes_profile: Some("p".into()),
        resumed: None,
    });
    assert_eq!(
        round_trip(&attach),
        json!({"group": "hermesActions", "request": {"type": "attach",
            "harnessId": "h", "roomId": "r", "sessionId": "s",
            "hermesProfile": "p", "resumed": null}})
    );
    assert_eq!(attach.name(), "hermesActions.attach");
    let detach = Request::HermesActions(HermesActionsRequest::Detach {
        harness_id: "h".into(),
    });
    assert_eq!(round_trip(&detach)["request"]["harnessId"], "h");
    assert_eq!(detach.name(), "hermesActions.detach");
    let turn_end = Request::HermesActions(HermesActionsRequest::TurnEnd {
        harness_id: "h".into(),
    });
    round_trip(&turn_end);
    assert_eq!(turn_end.name(), "hermesActions.turnEnd");
}

#[test]
fn harness_log_requests_round_trip_with_camel_case_fields() {
    let req = Request::HarnessLog(HarnessLogRequest::ActionsByRoomAndKind {
        room_id: "r".into(),
        kind: "plan_change".into(),
        since_ms: 5,
        limit: 10,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "harnessLog", "request": {"type": "actionsByRoomAndKind",
            "roomId": "r", "kind": "plan_change", "sinceMs": 5, "limit": 10}})
    );
    assert_eq!(req.name(), "harnessLog.actionsByRoomAndKind");
    let sizes = Request::HarnessLog(HarnessLogRequest::ContextSizes {
        harness_ids: vec!["h".into()],
    });
    assert_eq!(round_trip(&sizes)["request"]["harnessIds"], json!(["h"]));
    round_trip(&Request::HarnessLog(HarnessLogRequest::EventsByHarness {
        harness_id: "h".into(),
        since_ms: 0,
        limit: 1,
    }));
}

#[test]
fn design_requests_round_trip() {
    let req = Request::Design(DesignRequest::WatchStart {
        room_id: "r".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "design", "request": {"type": "watchStart", "roomId": "r"}})
    );
    assert_eq!(req.name(), "design.watchStart");
    for (r, name) in [
        (
            DesignRequest::PreviewBase {
                room_id: "r".into(),
            },
            "design.previewBase",
        ),
        (
            DesignRequest::ListEntries {
                room_id: "r".into(),
            },
            "design.listEntries",
        ),
    ] {
        let req = Request::Design(r);
        round_trip(&req);
        assert_eq!(req.name(), name);
    }
}

#[test]
fn todos_requests_round_trip() {
    let req = Request::Todos(TodosRequest::Save {
        todos: vec![json!({"id": 1})],
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "todos", "request": {"type": "save", "todos": [{"id": 1}]}})
    );
    assert_eq!(req.name(), "todos.save");
    assert_eq!(
        round_trip(&Request::Todos(TodosRequest::Load)),
        json!({"group": "todos", "request": {"type": "load"}})
    );
}

#[test]
fn daemon_requests_round_trip() {
    let req = Request::Daemon(DaemonRequest::Stop);
    assert_eq!(
        round_trip(&req),
        json!({"group": "daemon", "request": {"type": "stop"}})
    );
    assert_eq!(req.name(), "daemon.stop");
    assert_eq!(
        round_trip(&Request::Daemon(DaemonRequest::Status)),
        json!({"group": "daemon", "request": {"type": "status"}})
    );
    let perf = Request::Daemon(DaemonRequest::PerfSpans);
    assert_eq!(
        round_trip(&perf),
        json!({"group": "daemon", "request": {"type": "perfSpans"}})
    );
    assert_eq!(perf.name(), "daemon.perfSpans");
}

#[test]
fn agent_api_requests_round_trip_with_camel_case_fields() {
    let req = Request::AgentApi(AgentApiRequest::RequestComplete {
        id: "i".into(),
        ok: None,
        error: Some("e".into()),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "agentApi", "request": {"type": "requestComplete",
            "id": "i", "ok": null, "error": "e"}})
    );
    assert_eq!(req.name(), "agentApi.requestComplete");
    let unread = Request::AgentApi(AgentApiRequest::MailUnread {
        room_id: "r".into(),
        harness_id: "h".into(),
    });
    assert_eq!(round_trip(&unread)["request"]["roomId"], "r");
    round_trip(&Request::AgentApi(AgentApiRequest::Status));
    assert_eq!(
        round_trip(&Request::AgentApi(AgentApiRequest::MailLastStatusByRoom)),
        json!({"group": "agentApi", "request": {"type": "mailLastStatusByRoom"}})
    );
}

#[test]
fn harness_argv_requests_round_trip() {
    let req = Request::HarnessArgv(HarnessArgvRequest::RoomsResumeCmds {
        input: json!({"rooms": []}),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "harnessArgv", "request": {"type": "roomsResumeCmds",
            "input": {"rooms": []}}})
    );
    assert_eq!(req.name(), "harnessArgv.roomsResumeCmds");
    round_trip(&Request::HarnessArgv(HarnessArgvRequest::FreshCmd {
        input: json!({"kind": "claude"}),
    }));
}

#[test]
fn gate_requests_pin_the_wire_form() {
    let recheck = Request::Rooms(RoomsRequest::RecheckGate {
        room_id: "r1".into(),
    });
    assert_eq!(
        round_trip(&recheck),
        json!({"group": "rooms", "request": {"type": "recheckGate", "roomId": "r1"}})
    );
    assert_eq!(recheck.name(), "rooms.recheckGate");
    let confirm = Request::Rooms(RoomsRequest::ConfirmSameRepo {
        room_id: "r2".into(),
    });
    assert_eq!(
        round_trip(&confirm),
        json!({"group": "rooms", "request": {"type": "confirmSameRepo", "roomId": "r2"}})
    );
    assert_eq!(confirm.name(), "rooms.confirmSameRepo");
    // Neither takes a stream.
    assert_eq!(recheck.stream_kind(), None);
    assert_eq!(confirm.stream_kind(), None);
}

#[test]
fn design_fetch_pins_the_wire_form() {
    let req = Request::Design(DesignRequest::Fetch {
        room_id: "r".into(),
        path: "a/b.html".into(),
        query: Some("dpr=2".into()),
        offset: 7,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "design", "request": {"type": "fetch", "roomId": "r",
            "path": "a/b.html", "query": "dpr=2", "offset": 7}})
    );
    assert_eq!(req.name(), "design.fetch");
}

#[test]
fn telemetry_requests_round_trip_with_camel_case_fields() {
    let req = Request::Telemetry(TelemetryRequest::Rollup {
        scope: TelemetryScope::Room {
            room_id: "r".into(),
        },
        window: TelemetryWindow::Last7Days,
        group_by: TelemetryGroupBy::Model,
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "telemetry", "request": {"type": "rollup",
            "scope": {"type": "room", "roomId": "r"},
            "window": {"type": "last7Days"}, "groupBy": "model"}})
    );
    assert_eq!(req.name(), "telemetry.rollup");
}
