use std::fmt::Debug;

use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;

fn caller() -> PeerCaller {
    PeerCaller {
        room_id: "s1".into(),
        harness_id: Some("h1".into()),
        room_name: Some("fix".into()),
        harness_name: Some("claude".into()),
    }
}

fn bare_caller() -> PeerCaller {
    PeerCaller {
        room_id: "s1".into(),
        harness_id: None,
        room_name: None,
        harness_name: None,
    }
}

fn caller_json() -> Value {
    json!({"roomId": "s1", "harnessId": "h1", "roomName": "fix", "harnessName": "claude"})
}

fn pin<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T, expected: &Value) {
    assert_eq!(&serde_json::to_value(value).unwrap(), expected);
    assert_eq!(
        &serde_json::from_value::<T>(expected.clone()).unwrap(),
        value
    );
}

#[test]
fn mail_deliver_is_pinned_as_text() {
    let r = PeerRequest::MailDeliver {
        message_id: "m1".into(),
        from: bare_caller(),
        to: "s2".into(),
        body: "hi".into(),
        sent_ms: 7,
    };
    let literal = r#"{"type":"mailDeliver","messageId":"m1","from":{"roomId":"s1"},"to":"s2","body":"hi","sentMs":7}"#;
    assert_eq!(serde_json::to_string(&r).unwrap(), literal);
    assert_eq!(serde_json::from_str::<PeerRequest>(literal).unwrap(), r);
    assert_eq!(r.name(), "mailDeliver");
}

#[test]
fn read_requests_are_pinned() {
    for (r, v) in [
        (PeerRequest::ListRooms {}, json!({"type": "listRooms"})),
        (
            PeerRequest::GetRoom {
                room_id: "s1".into(),
            },
            json!({"type": "getRoom", "roomId": "s1"}),
        ),
        (
            PeerRequest::ListHarnesses { room_id: None },
            json!({"type": "listHarnesses"}),
        ),
        (
            PeerRequest::ListHarnesses {
                room_id: Some("s1".into()),
            },
            json!({"type": "listHarnesses", "roomId": "s1"}),
        ),
        (
            PeerRequest::FindRoomsForPath { path: "/w".into() },
            json!({"type": "findRoomsForPath", "path": "/w"}),
        ),
    ] {
        pin(&r, &v);
        assert_eq!(v["type"], r.name());
    }
}

#[test]
fn verb_requests_are_pinned_with_every_optional() {
    let create = PeerRequest::CreateRoom {
        caller: caller(),
        path: "/r".into(),
        branch_mode: Some("worktree".into()),
        branch: Some("b".into()),
        base_branch: Some("main".into()),
        task: "t".into(),
        kind: Some("claude".into()),
        agent: Some("a".into()),
        prompt: Some("p".into()),
    };
    pin(
        &create,
        &json!({"type": "createRoom", "caller": caller_json(), "path": "/r",
            "branchMode": "worktree", "branch": "b", "baseBranch": "main", "task": "t",
            "kind": "claude", "agent": "a", "prompt": "p"}),
    );
    pin(
        &PeerRequest::CloseRoom {
            caller: caller(),
            room_id: "s2".into(),
        },
        &json!({"type": "closeRoom", "caller": caller_json(), "roomId": "s2"}),
    );
    pin(
        &PeerRequest::OpenHarness {
            caller: caller(),
            room_id: "s2".into(),
            kind: Some("claude".into()),
            agent: Some("a".into()),
            prompt: Some("p".into()),
        },
        &json!({"type": "openHarness", "caller": caller_json(), "roomId": "s2",
            "kind": "claude", "agent": "a", "prompt": "p"}),
    );
    pin(
        &PeerRequest::CloseHarness {
            caller: caller(),
            harness_id: "h2".into(),
        },
        &json!({"type": "closeHarness", "caller": caller_json(), "harnessId": "h2"}),
    );
}

#[test]
fn verb_requests_omit_absent_optionals() {
    pin(
        &PeerRequest::CreateRoom {
            caller: bare_caller(),
            path: "/r".into(),
            branch_mode: None,
            branch: None,
            base_branch: None,
            task: "t".into(),
            kind: None,
            agent: None,
            prompt: None,
        },
        &json!({"type": "createRoom", "caller": {"roomId": "s1"}, "path": "/r", "task": "t"}),
    );
    pin(
        &PeerRequest::OpenHarness {
            caller: bare_caller(),
            room_id: "s2".into(),
            kind: None,
            agent: None,
            prompt: None,
        },
        &json!({"type": "openHarness", "caller": {"roomId": "s1"}, "roomId": "s2"}),
    );
}

#[test]
fn forged_fields_and_unknown_types_are_refused() {
    let mail = json!({"type": "mailDeliver", "messageId": "m", "from": {"roomId": "s1"},
        "to": "s2", "body": "b", "sentMs": 1});
    assert!(serde_json::from_value::<PeerRequest>(mail.clone()).is_ok());
    for key in ["notice", "aboutMessageId", "fromDaemonId"] {
        let mut forged = mail.clone();
        forged[key] = json!("x");
        let err = serde_json::from_value::<PeerRequest>(forged).unwrap_err();
        assert!(err.to_string().contains("unknown field"), "{key}: {err}");
    }
    let mut forged = mail;
    forged["from"]["daemonId"] = json!("d");
    let err = serde_json::from_value::<PeerRequest>(forged).unwrap_err();
    assert!(err.to_string().contains("unknown field"), "{err}");
    let err = serde_json::from_value::<PeerRequest>(json!({"type": "listRooms", "limit": 1}))
        .unwrap_err();
    assert!(err.to_string().contains("unknown field"), "{err}");
    let err = serde_json::from_value::<PeerRequest>(json!({"type": "signOff"})).unwrap_err();
    assert!(err.to_string().contains("unknown variant"), "{err}");
}

#[test]
fn debug_hides_bodies_and_prompts() {
    let mail = PeerRequest::MailDeliver {
        message_id: "m".into(),
        from: caller(),
        to: "s2".into(),
        body: "secret-body".into(),
        sent_ms: 1,
    };
    let create = PeerRequest::CreateRoom {
        caller: caller(),
        path: "/r".into(),
        branch_mode: None,
        branch: None,
        base_branch: None,
        task: "t".into(),
        kind: None,
        agent: None,
        prompt: Some("secret-prompt".into()),
    };
    let open = PeerRequest::OpenHarness {
        caller: caller(),
        room_id: "s2".into(),
        kind: None,
        agent: None,
        prompt: Some("secret-prompt".into()),
    };
    for r in [mail, create, open] {
        for shown in [
            format!("{r:?}"),
            format!("{:?}", crate::Request::Peer(r.clone())),
            format!("{:?}", crate::wire::ClientCall::Peer { request: r.clone() }),
        ] {
            assert!(!shown.contains("secret-"), "{shown}");
            assert!(shown.contains("<redacted>"), "{shown}");
        }
    }
}

fn full_attribution() -> PeerAttribution {
    PeerAttribution {
        daemon_id: Some("d".into()),
        room_id: "s1".into(),
        harness_id: Some("h1".into()),
    }
}

fn attribution_json() -> Value {
    json!({"daemonId": "d", "roomId": "s1", "harnessId": "h1"})
}

fn harness() -> PeerHarness {
    PeerHarness {
        room_id: "s1".into(),
        room_name: "fix".into(),
        harness_id: "h1".into(),
        name: "claude".into(),
        kind: "claude".into(),
        agent: Some("a".into()),
        phase: "running".into(),
        outstanding_subagents: Some(1),
        outstanding_background_tasks: Some(2),
    }
}

fn harness_json() -> Value {
    json!({"roomId": "s1", "roomName": "fix", "harnessId": "h1", "name": "claude",
        "kind": "claude", "agent": "a", "phase": "running", "outstandingSubagents": 1,
        "outstandingBackgroundTasks": 2})
}

/// Every reply with all optionals set, with its wire form.
fn full_replies() -> Vec<(Value, Value)> {
    fn entry<T: Serialize + DeserializeOwned + PartialEq + Debug>(
        value: T,
        expected: Value,
    ) -> (Value, Value) {
        pin(&value, &expected);
        (serde_json::to_value(value).unwrap(), expected)
    }
    vec![
        entry(full_attribution(), attribution_json()),
        entry(
            PeerMailDelivered {
                room_id: "s1".into(),
                room_name: Some("fix".into()),
                harness_id: "h1".into(),
                harness_name: Some("claude".into()),
            },
            json!({"roomId": "s1", "roomName": "fix", "harnessId": "h1",
                "harnessName": "claude"}),
        ),
        entry(
            PeerRoomList {
                rooms: vec![PeerRoomSummary {
                    room_id: "s1".into(),
                    name: "fix".into(),
                    cwd: Some("/w".into()),
                    repo_root: Some("/r".into()),
                    branch: Some("b".into()),
                    archived: true,
                    retired: true,
                    harness_count: 2,
                    created_by: Some(full_attribution()),
                    lead_harness_id: Some("h1".into()),
                    base_sha: Some("abc".into()),
                    prompt_first_line: Some("go".into()),
                    lifecycle: "open".into(),
                }],
                has_more: true,
                unreadable_rooms: 1,
            },
            json!({"rooms": [{"roomId": "s1", "name": "fix", "cwd": "/w", "repoRoot": "/r",
                "branch": "b", "archived": true, "retired": true, "harnessCount": 2,
                "createdBy": attribution_json(), "leadHarnessId": "h1", "baseSha": "abc",
                "promptFirstLine": "go", "lifecycle": "open"}],
                "hasMore": true, "unreadableRooms": 1}),
        ),
        entry(harness(), harness_json()),
        entry(
            PeerHarnessList {
                harnesses: vec![harness()],
                has_more: true,
            },
            json!({"harnesses": [harness_json()], "hasMore": true}),
        ),
        entry(
            PeerRoomDetail {
                room_id: "s1".into(),
                name: "fix".into(),
                cwd: Some("/w".into()),
                repo_root: Some("/r".into()),
                branch: Some("b".into()),
                created_by: Some(full_attribution()),
                base_sha: Some("abc".into()),
                prompt_first_line: Some("go".into()),
                harnesses: vec![harness()],
            },
            json!({"roomId": "s1", "name": "fix", "cwd": "/w", "repoRoot": "/r",
                "branch": "b", "createdBy": attribution_json(), "baseSha": "abc",
                "promptFirstLine": "go", "harnesses": [harness_json()]}),
        ),
        entry(
            PeerPathMatches {
                rooms: vec![PeerPathMatch {
                    room_id: "s1".into(),
                    name: "fix".into(),
                    cwd: "/w".into(),
                    repo_root: Some("/r".into()),
                    branch: Some("b".into()),
                    archived: false,
                    safe_to_remove: false,
                    retired: false,
                    repo_mismatch: true,
                    match_kind: "exact".into(),
                }],
                has_more: true,
                unreadable_rooms: 1,
            },
            json!({"rooms": [{"roomId": "s1", "name": "fix", "cwd": "/w", "repoRoot": "/r",
                "branch": "b", "archived": false, "safeToRemove": false, "retired": false,
                "repoMismatch": true, "match": "exact"}],
                "hasMore": true, "unreadableRooms": 1}),
        ),
        entry(
            PeerRoomCreated {
                room_id: "s1".into(),
                name: "fix".into(),
                cwd: Some("/w".into()),
                repo: Some("r".into()),
                branch: Some("b".into()),
                harness_id: "h1".into(),
                kind: "claude".into(),
                agent: Some("a".into()),
                message_id: Some("m".into()),
                base_behind_upstream: Some(3),
            },
            json!({"roomId": "s1", "name": "fix", "cwd": "/w", "repo": "r", "branch": "b",
                "harnessId": "h1", "kind": "claude", "agent": "a", "messageId": "m",
                "baseBehindUpstream": 3}),
        ),
        entry(
            PeerRoomClosed {
                room_id: "s1".into(),
                archived: 9,
                closed_by: full_attribution(),
            },
            json!({"roomId": "s1", "archived": 9, "closedBy": attribution_json()}),
        ),
        entry(
            PeerHarnessOpened {
                room_id: "s1".into(),
                harness_id: "h2".into(),
                kind: "claude".into(),
                agent: Some("a".into()),
                name: "claude 2".into(),
                message_id: Some("m".into()),
            },
            json!({"roomId": "s1", "harnessId": "h2", "kind": "claude", "agent": "a",
                "name": "claude 2", "messageId": "m"}),
        ),
        entry(
            PeerHarnessClosed {
                room_id: "s1".into(),
                harness_id: "h2".into(),
                phase: "idle".into(),
                closed_by: full_attribution(),
            },
            json!({"roomId": "s1", "harnessId": "h2", "phase": "idle",
                "closedBy": attribution_json()}),
        ),
    ]
}

#[test]
fn replies_are_pinned_and_never_carry_private_fields() {
    fn check(v: &Value) {
        match v {
            Value::Object(map) => {
                for (key, inner) in map {
                    let key = key.to_lowercase().replace('_', "");
                    assert!(
                        !["signoff", "sessionid", "laststatus", "url"].contains(&key.as_str()),
                        "{key}"
                    );
                    check(inner);
                }
            }
            Value::Array(items) => items.iter().for_each(check),
            _ => {}
        }
    }
    let replies = full_replies();
    assert_eq!(replies.len(), 11);
    for (actual, expected) in &replies {
        assert_eq!(actual, expected);
        check(actual);
    }
}

#[test]
fn replies_omit_absent_optionals() {
    let bare = PeerAttribution {
        daemon_id: None,
        room_id: "s1".into(),
        harness_id: None,
    };
    pin(&bare, &json!({"roomId": "s1"}));
    pin(
        &PeerMailDelivered {
            room_id: "s1".into(),
            room_name: None,
            harness_id: "h1".into(),
            harness_name: None,
        },
        &json!({"roomId": "s1", "harnessId": "h1"}),
    );
    pin(
        &PeerRoomSummary {
            room_id: "s1".into(),
            name: "n".into(),
            cwd: None,
            repo_root: None,
            branch: None,
            archived: false,
            retired: false,
            harness_count: 0,
            created_by: None,
            lead_harness_id: None,
            base_sha: None,
            prompt_first_line: None,
            lifecycle: "open".into(),
        },
        &json!({"roomId": "s1", "name": "n", "archived": false, "retired": false,
            "harnessCount": 0, "lifecycle": "open"}),
    );
    pin(
        &PeerHarness {
            agent: None,
            outstanding_subagents: None,
            outstanding_background_tasks: None,
            ..harness()
        },
        &json!({"roomId": "s1", "roomName": "fix", "harnessId": "h1", "name": "claude",
            "kind": "claude", "phase": "running"}),
    );
    pin(
        &PeerRoomDetail {
            room_id: "s1".into(),
            name: "n".into(),
            cwd: None,
            repo_root: None,
            branch: None,
            created_by: None,
            base_sha: None,
            prompt_first_line: None,
            harnesses: vec![],
        },
        &json!({"roomId": "s1", "name": "n", "harnesses": []}),
    );
    pin(
        &PeerPathMatch {
            room_id: "s1".into(),
            name: "n".into(),
            cwd: "/w".into(),
            repo_root: None,
            branch: None,
            archived: true,
            safe_to_remove: true,
            retired: true,
            repo_mismatch: false,
            match_kind: "inside".into(),
        },
        &json!({"roomId": "s1", "name": "n", "cwd": "/w", "archived": true,
            "safeToRemove": true, "retired": true, "repoMismatch": false, "match": "inside"}),
    );
    pin(
        &PeerRoomCreated {
            room_id: "s1".into(),
            name: "n".into(),
            cwd: None,
            repo: None,
            branch: None,
            harness_id: "h1".into(),
            kind: "claude".into(),
            agent: None,
            message_id: None,
            base_behind_upstream: None,
        },
        &json!({"roomId": "s1", "name": "n", "harnessId": "h1", "kind": "claude"}),
    );
    pin(
        &PeerHarnessOpened {
            room_id: "s1".into(),
            harness_id: "h2".into(),
            kind: "shell".into(),
            agent: None,
            name: "n".into(),
            message_id: None,
        },
        &json!({"roomId": "s1", "harnessId": "h2", "kind": "shell", "name": "n"}),
    );
}
