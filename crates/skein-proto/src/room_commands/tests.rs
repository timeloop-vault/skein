use serde_json::{Value, json};

use super::*;

fn room() -> Room {
    serde_json::from_value(
        json!({"id":"r1","name":"r","task":"","status":"idle","badge":0,
        "harnesses":[],"activeHarnessId":""}),
    )
    .unwrap()
}

fn harness() -> Harness {
    serde_json::from_value(json!({"id":"h1","kind":"claude","name":"h","status":"idle",
        "model":"","tokens":"0"}))
    .unwrap()
}

fn fields(v: &Value) -> serde_json::Map<String, Value> {
    v.as_object().unwrap().clone()
}

/// Serialize, check it parses back to the same JSON, return the JSON.
fn wire(cmd: &RoomCommand) -> Value {
    let a = serde_json::to_value(cmd).unwrap();
    let back: RoomCommand = serde_json::from_value(a.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), a);
    a
}

fn tag_and_keys(v: &Value) -> (String, Vec<String>) {
    let o = v.as_object().unwrap();
    let mut keys: Vec<String> = o.keys().cloned().collect();
    keys.sort();
    (o["type"].as_str().unwrap().to_owned(), keys)
}

#[test]
fn rename_room_has_the_documented_shape() {
    let v = wire(&RoomCommand::RenameRoom {
        room_id: "r".into(),
        name: "n".into(),
    });
    assert_eq!(v, json!({"type":"renameRoom","roomId":"r","name":"n"}));
}

#[test]
fn every_variant_uses_a_camel_case_tag_and_camel_case_fields() {
    let cases: Vec<(RoomCommand, &str, Vec<&str>)> = vec![
        (
            RoomCommand::CreateRoom { room: room() },
            "createRoom",
            vec!["room", "type"],
        ),
        (
            RoomCommand::ArchiveRoom {
                room_id: "r".into(),
                closed_by: Some(ClosedByRef {
                    room_id: "c".into(),
                    harness_id: None,
                    daemon_id: None,
                }),
            },
            "archiveRoom",
            vec!["closedBy", "roomId", "type"],
        ),
        (
            RoomCommand::UnarchiveRoom {
                room_id: "r".into(),
            },
            "unarchiveRoom",
            vec!["roomId", "type"],
        ),
        (
            RoomCommand::ReorderRooms {
                room_ids: vec!["a".into()],
            },
            "reorderRooms",
            vec!["roomIds", "type"],
        ),
        (
            RoomCommand::AddHarness {
                room_id: "r".into(),
                harness: harness(),
                activate: true,
            },
            "addHarness",
            vec!["activate", "harness", "roomId", "type"],
        ),
        (
            RoomCommand::CloseHarness {
                room_id: "r".into(),
                harness_id: "h".into(),
            },
            "closeHarness",
            vec!["harnessId", "roomId", "type"],
        ),
        (
            RoomCommand::RestartHarness {
                room_id: "r".into(),
                harness_id: "h".into(),
            },
            "restartHarness",
            vec!["harnessId", "roomId", "type"],
        ),
        (
            RoomCommand::SetHarnessAgent {
                room_id: "r".into(),
                harness_id: "h".into(),
                agent: Some("a".into()),
            },
            "setHarnessAgent",
            vec!["agent", "harnessId", "roomId", "type"],
        ),
        (
            RoomCommand::ReorderHarnesses {
                room_id: "r".into(),
                harness_ids: vec!["h".into()],
            },
            "reorderHarnesses",
            vec!["harnessIds", "roomId", "type"],
        ),
        (
            RoomCommand::PatchRoom {
                room_id: "r".into(),
                expected_revision: 3,
                fields: fields(&json!({"task":"t"})),
            },
            "patchRoom",
            vec!["expectedRevision", "fields", "roomId", "type"],
        ),
        (
            RoomCommand::PatchHarness {
                room_id: "r".into(),
                harness_id: "h".into(),
                expected_revision: 3,
                fields: fields(&json!({"name":"x"})),
            },
            "patchHarness",
            vec!["expectedRevision", "fields", "harnessId", "roomId", "type"],
        ),
    ];
    for (cmd, tag, keys) in cases {
        let (got_tag, got_keys) = tag_and_keys(&wire(&cmd));
        assert_eq!(got_tag, tag);
        assert_eq!(got_keys, keys, "{tag}");
    }
}

#[test]
fn archive_room_without_closed_by_parses_as_none() {
    let cmd: RoomCommand =
        serde_json::from_value(json!({"type":"archiveRoom","roomId":"r"})).unwrap();
    assert!(matches!(
        cmd,
        RoomCommand::ArchiveRoom {
            closed_by: None,
            ..
        }
    ));
}

#[test]
fn set_harness_agent_without_agent_parses_as_none() {
    let cmd: RoomCommand =
        serde_json::from_value(json!({"type":"setHarnessAgent","roomId":"r","harnessId":"h"}))
            .unwrap();
    assert!(matches!(
        cmd,
        RoomCommand::SetHarnessAgent { agent: None, .. }
    ));
}

#[test]
fn add_harness_without_activate_parses_as_false() {
    let cmd: RoomCommand = serde_json::from_value(
        json!({"type":"addHarness","roomId":"r","harness":serde_json::to_value(harness()).unwrap()}),
    )
    .unwrap();
    assert!(matches!(
        cmd,
        RoomCommand::AddHarness {
            activate: false,
            ..
        }
    ));
}

#[test]
fn closed_by_ref_omits_a_missing_harness_id() {
    let v = serde_json::to_value(ClosedByRef {
        room_id: "c".into(),
        harness_id: None,
        daemon_id: None,
    })
    .unwrap();
    assert_eq!(v, json!({"roomId":"c"}));
    let back: ClosedByRef = serde_json::from_value(json!({"roomId":"c"})).unwrap();
    assert_eq!(back.harness_id, None);
    assert_eq!(back.daemon_id, None);
    let v = json!({"roomId":"c","daemonId":"d"});
    let back: ClosedByRef = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(back).unwrap(), v);
    let v = serde_json::to_value(ClosedByRef {
        room_id: "c".into(),
        harness_id: Some("h".into()),
        daemon_id: None,
    })
    .unwrap();
    assert_eq!(v, json!({"roomId":"c","harnessId":"h"}));
}

#[test]
fn a_patch_null_survives_the_wire_as_null() {
    let cmd: RoomCommand = serde_json::from_value(json!({
        "type":"patchRoom","roomId":"r","expectedRevision":1,"fields":{"branch":null}
    }))
    .unwrap();
    let RoomCommand::PatchRoom { fields, .. } = cmd else {
        panic!("not a patchRoom");
    };
    assert_eq!(fields.get("branch"), Some(&Value::Null));
}

#[test]
fn execute_outcome_has_the_documented_shape() {
    let out = RoomsExecuteOutcome {
        refused: vec![RefusedCommand {
            index: 2,
            reason: "exists".into(),
        }],
        revisions: vec![RoomRevision {
            room_id: "r".into(),
            revision: 4,
        }],
    };
    let v = serde_json::to_value(&out).unwrap();
    assert_eq!(
        v,
        json!({
            "refused":[{"index":2,"reason":"exists"}],
            "revisions":[{"roomId":"r","revision":4}]
        })
    );
    let back: RoomsExecuteOutcome = serde_json::from_value(v).unwrap();
    assert_eq!(back.revisions, out.revisions);
    assert_eq!(back.refused[0].index, 2);
}

#[test]
fn set_harness_front_end_has_the_documented_wire_shape() {
    let cmd = RoomCommand::SetHarnessFrontEnd {
        room_id: "r1".into(),
        harness_id: "h1".into(),
        front_end: crate::rooms::FrontEnd::Structured,
    };
    let v = serde_json::to_value(&cmd).unwrap();
    assert_eq!(
        v,
        json!({"type":"setHarnessFrontEnd","roomId":"r1","harnessId":"h1","frontEnd":"structured"})
    );
    let back: RoomCommand = serde_json::from_value(v).unwrap();
    assert!(matches!(
        back,
        RoomCommand::SetHarnessFrontEnd {
            front_end: crate::rooms::FrontEnd::Structured,
            ..
        }
    ));
}

fn pinned(cmd: &RoomCommand, expected: &Value) {
    assert_eq!(&wire(cmd), expected);
}

#[test]
fn the_758_commands_have_the_documented_wire_shapes() {
    pinned(
        &RoomCommand::StartShell {
            room_id: "r1".into(),
            harness_id: "h1".into(),
            argv: vec!["pwsh".into()],
        },
        &json!({"type":"startShell","roomId":"r1","harnessId":"h1","argv":["pwsh"]}),
    );
    pinned(
        &RoomCommand::SetShellClaim {
            room_id: "r1".into(),
            harness_id: "h1".into(),
            session_id: "s".into(),
            port: Some(7),
        },
        &json!({"type":"setShellClaim","roomId":"r1","harnessId":"h1","sessionId":"s","port":7}),
    );
    pinned(
        &RoomCommand::ReleaseShellClaim {
            room_id: "r1".into(),
            harness_id: "h1".into(),
        },
        &json!({"type":"releaseShellClaim","roomId":"r1","harnessId":"h1"}),
    );
    pinned(
        &RoomCommand::DeleteRoom {
            room_id: "r1".into(),
        },
        &json!({"type":"deleteRoom","roomId":"r1"}),
    );
    pinned(
        &RoomCommand::SetRoomRetired {
            room_id: "r1".into(),
            retired: true,
        },
        &json!({"type":"setRoomRetired","roomId":"r1","retired":true}),
    );
    pinned(
        &RoomCommand::RepointRoom {
            room_id: "r1".into(),
            cwd: "/x".into(),
            repo_root: Some("/y".into()),
            repo_identity: Some(crate::rooms::RepoIdentity {
                root_commits: vec!["abc".into()],
                origin_url: None,
            }),
        },
        &json!({"type":"repointRoom","roomId":"r1","cwd":"/x","repoRoot":"/y",
            "repoIdentity":{"rootCommits":["abc"]}}),
    );
    pinned(
        &RoomCommand::RenameHarness {
            room_id: "r1".into(),
            harness_id: "h1".into(),
            name: "n".into(),
        },
        &json!({"type":"renameHarness","roomId":"r1","harnessId":"h1","name":"n"}),
    );
    pinned(
        &RoomCommand::SetActiveHarness {
            room_id: "r1".into(),
            harness_id: "h1".into(),
        },
        &json!({"type":"setActiveHarness","roomId":"r1","harnessId":"h1"}),
    );
}

#[test]
fn optional_fields_of_the_758_commands_may_be_absent() {
    let c: RoomCommand = serde_json::from_value(
        json!({"type":"setShellClaim","roomId":"r","harnessId":"h","sessionId":"s"}),
    )
    .unwrap();
    assert!(matches!(c, RoomCommand::SetShellClaim { port: None, .. }));
    let c: RoomCommand =
        serde_json::from_value(json!({"type":"repointRoom","roomId":"r","cwd":"/x"})).unwrap();
    assert!(matches!(
        c,
        RoomCommand::RepointRoom {
            repo_root: None,
            repo_identity: None,
            ..
        }
    ));
}
