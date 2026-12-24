use serde_json::json;

use super::{DesiredRun, Harness, LaunchMode, Room};

fn blob(extra: &serde_json::Value) -> serde_json::Value {
    let mut v = json!({
        "id": "h1", "kind": "claude", "name": "c", "status": "idle",
        "model": "m", "tokens": "0", "cmd": ["claude"]
    });
    if let (Some(base), Some(add)) = (v.as_object_mut(), extra.as_object()) {
        base.extend(add.clone());
    }
    v
}

#[test]
fn an_old_blob_without_launch_parses_as_none_and_stays_without_the_key() {
    let h: Harness = serde_json::from_value(blob(&json!({}))).expect("parse");
    assert_eq!(h.launch, None);
    let back = serde_json::to_value(&h).expect("serialize");
    assert!(back.get("launch").is_none());
}

#[test]
fn an_old_blob_wants_run_at_generation_zero_and_stays_without_the_keys() {
    let h: Harness = serde_json::from_value(blob(&json!({}))).expect("parse");
    assert_eq!((h.desired_run, h.restart_gen), (None, None));
    assert!(h.wants_run());
    assert_eq!(h.restart_generation(), 0);
    let back = serde_json::to_value(&h).expect("serialize");
    assert!(back.get("desiredRun").is_none() && back.get("restartGen").is_none());
}

#[test]
fn stopped_and_a_generation_round_trip() {
    let h: Harness = serde_json::from_value(blob(&json!({
        "desiredRun": "stopped", "restartGen": 3
    })))
    .expect("parse");
    assert_eq!(h.desired_run, Some(DesiredRun::Stopped));
    assert!(!h.wants_run());
    assert_eq!(h.restart_generation(), 3);
    let back = serde_json::to_value(&h).expect("serialize");
    assert_eq!(back["desiredRun"], json!("stopped"));
    assert_eq!(back["restartGen"], json!(3));
    let running: Harness =
        serde_json::from_value(blob(&json!({"desiredRun": "running"}))).expect("parse");
    assert!(running.wants_run());
}

#[test]
fn the_shell_form_round_trips() {
    let h: Harness = serde_json::from_value(blob(&json!({
        "launch": {"mode": "shell", "argv": ["pwsh.exe"]}
    })))
    .expect("parse");
    assert_eq!(
        h.launch,
        Some(LaunchMode::Shell {
            argv: vec!["pwsh.exe".to_owned()]
        })
    );
    let back = serde_json::to_value(&h).expect("serialize");
    assert_eq!(
        back["launch"],
        json!({"mode": "shell", "argv": ["pwsh.exe"]})
    );
}

#[test]
fn the_tool_form_is_just_a_mode_tag() {
    assert_eq!(
        serde_json::to_value(LaunchMode::Tool).expect("serialize"),
        json!({"mode": "tool"})
    );
    let back: LaunchMode = serde_json::from_value(json!({"mode": "tool"})).expect("parse");
    assert_eq!(back, LaunchMode::Tool);
}

#[test]
fn a_room_blob_without_revision_parses_as_zero() {
    let v = json!({"id":"r1","name":"r","task":"","status":"idle","badge":0,
        "harnesses":[],"activeHarnessId":""});
    let r: Room = serde_json::from_value(v).expect("parse");
    assert_eq!(r.revision, 0);
    let back = serde_json::to_value(&r).expect("serialize");
    assert_eq!(back["revision"], 0, "always serialized");
}

#[test]
fn a_room_blob_without_gate_parses_as_not_gated_and_stays_without_the_key() {
    let v = json!({"id":"r1","name":"r","task":"","status":"idle","badge":0,
        "harnesses":[],"activeHarnessId":""});
    let r: Room = serde_json::from_value(v).expect("parse");
    assert_eq!(r.gate, None);
    assert!(serde_json::to_value(&r).unwrap().get("gate").is_none());
}

#[test]
fn the_room_gate_has_the_documented_wire_form() {
    for (gate, wire) in [
        (super::RoomGate::MissingFolder, "missingFolder"),
        (super::RoomGate::RepoMismatch, "repoMismatch"),
    ] {
        let v = json!({"id":"r1","name":"r","task":"","status":"idle","badge":0,
            "harnesses":[],"activeHarnessId":"","gate":wire});
        let r: Room = serde_json::from_value(v).expect("parse");
        assert_eq!(r.gate, Some(gate));
        assert_eq!(serde_json::to_value(&r).unwrap()["gate"], wire);
    }
}

#[test]
fn a_room_revision_round_trips_under_its_camel_case_key() {
    let v = json!({"id":"r1","name":"r","task":"","status":"idle","badge":0,
        "harnesses":[],"activeHarnessId":"","revision":7});
    let r: Room = serde_json::from_value(v).expect("parse");
    assert_eq!(r.revision, 7);
    assert_eq!(serde_json::to_value(&r).unwrap()["revision"], 7);
}

#[test]
fn front_end_is_absent_by_default_and_omitted_from_the_wire() {
    let h: Harness = serde_json::from_value(blob(&json!({}))).expect("parse");
    assert_eq!(h.front_end, None);
    assert!(!h.is_structured());
    let back = serde_json::to_value(&h).expect("serialize");
    assert!(back.get("frontEnd").is_none());
}

#[test]
fn front_end_structured_round_trips_and_pty_is_not_structured() {
    let h: Harness =
        serde_json::from_value(blob(&json!({"frontEnd":"structured"}))).expect("parse");
    assert_eq!(h.front_end, Some(super::FrontEnd::Structured));
    assert!(h.is_structured());
    let back = serde_json::to_value(&h).expect("serialize");
    assert_eq!(back["frontEnd"], "structured");
    let p: Harness = serde_json::from_value(blob(&json!({"frontEnd":"pty"}))).expect("parse");
    assert!(!p.is_structured());
    assert_eq!(serde_json::to_value(&p).unwrap()["frontEnd"], "pty");
}

#[test]
fn last_size_is_absent_in_an_old_blob_and_omitted_from_the_wire() {
    let h: Harness = serde_json::from_value(blob(&json!({}))).expect("parse");
    assert_eq!(h.last_size, None);
    let back = serde_json::to_value(&h).expect("serialize");
    assert!(back.get("lastSize").is_none());
}

#[test]
fn last_size_has_the_documented_wire_form() {
    let h: Harness =
        serde_json::from_value(blob(&json!({"lastSize":{"rows":30,"cols":100}}))).expect("parse");
    assert_eq!(
        h.last_size,
        Some(super::TermSize {
            rows: 30,
            cols: 100
        })
    );
    let back = serde_json::to_value(&h).expect("serialize");
    assert_eq!(back["lastSize"], json!({"rows":30,"cols":100}));
}

#[test]
fn session_options_are_empty_in_an_old_blob_and_omitted_from_the_wire() {
    let h: Harness = serde_json::from_value(blob(&json!({}))).expect("parse");
    assert!(h.session_options.is_empty());
    let back = serde_json::to_value(&h).expect("serialize");
    assert!(back.get("sessionOptions").is_none());
}

#[test]
fn session_options_round_trip() {
    let options = json!({"model":"x","effort":"low"});
    let h: Harness =
        serde_json::from_value(blob(&json!({"sessionOptions": options}))).expect("parse");
    assert_eq!(h.session_options.len(), 2);
    assert_eq!(h.session_options["model"], "x");
    assert_eq!(h.session_options["effort"], "low");
    let back = serde_json::to_value(&h).expect("serialize");
    assert_eq!(back["sessionOptions"], options);
}

#[test]
fn attribution_without_a_daemon_id_parses_and_stays_without_one() {
    let old = json!({
        "id": "s1", "name": "n", "task": "t", "status": "idle", "badge": 0,
        "harnesses": [{"id": "h1", "kind": "claude", "name": "c", "status": "idle",
            "model": "", "tokens": "", "createdBy": {"roomId": "s2"}}],
        "activeHarnessId": "h1",
        "createdBy": {"roomId": "s2", "harnessId": "h2"},
        "closedBy": {"roomId": "s2", "at": 5}
    });
    let room: Room = serde_json::from_value(old).expect("parse");
    assert_eq!(
        room.created_by.as_ref().and_then(|c| c.daemon_id.as_ref()),
        None
    );
    assert_eq!(
        room.closed_by.as_ref().and_then(|c| c.daemon_id.as_ref()),
        None
    );
    let back = serde_json::to_value(&room).expect("serialize");
    assert_eq!(
        back["createdBy"],
        json!({"roomId": "s2", "harnessId": "h2"})
    );
    assert_eq!(back["closedBy"], json!({"roomId": "s2", "at": 5}));
    assert_eq!(back["harnesses"][0]["createdBy"], json!({"roomId": "s2"}));
}

#[test]
fn attribution_carries_a_peer_daemon_id() {
    use super::{ClosedBy, CreatedBy, HarnessCreatedBy};

    let created = json!({"roomId": "s2", "harnessId": "h2", "daemonId": "d"});
    let c: CreatedBy = serde_json::from_value(created.clone()).expect("parse");
    assert_eq!(c.daemon_id.as_deref(), Some("d"));
    assert_eq!(serde_json::to_value(&c).expect("serialize"), created);
    let h: HarnessCreatedBy = serde_json::from_value(created.clone()).expect("parse");
    assert_eq!(serde_json::to_value(&h).expect("serialize"), created);
    let closed = json!({"roomId": "s2", "at": 5, "daemonId": "d"});
    let c: ClosedBy = serde_json::from_value(closed.clone()).expect("parse");
    assert_eq!(serde_json::to_value(&c).expect("serialize"), closed);
}
