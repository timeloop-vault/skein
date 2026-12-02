use serde_json::json;

use super::*;
use crate::room_mutations::RoomMutation;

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
    let apply: Request = serde_json::from_value(json!({
        "group": "rooms",
        "request": {"type": "apply", "clientId": "c2",
            "mutations": [{"type": "removeRoom", "roomId": "r1"}]}
    }))
    .unwrap();
    let Request::Rooms(RoomsRequest::Apply {
        client_id,
        mutations,
    }) = &apply
    else {
        panic!("not apply: {apply:?}");
    };
    assert_eq!(client_id, "c2");
    assert!(matches!(mutations[0], RoomMutation::RemoveRoom { .. }));
    assert_eq!(apply.name(), "rooms.apply");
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
    round_trip(&Request::Delivery(DeliveryRequest::SendPrompt {
        harness_id: "h".into(),
        body: "b".into(),
    }));
    round_trip(&Request::Delivery(DeliveryRequest::MailDeliverNow {
        harness_id: "h".into(),
    }));
    assert_eq!(
        round_trip(&Request::Delivery(DeliveryRequest::MailHeldSnapshot)),
        json!({"group": "delivery", "request": {"type": "mailHeldSnapshot"}})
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
