//! What a pass writes, for which rooms and harnesses, and that twice is once.

use serde_json::{Value, json};
use skein_harness::claude::{ResponseFold, row_from_value};

use super::*;
use crate::db::UsageRebuildStatus;
use crate::harness_actions_claude::api_usage::api_usage_action;

fn tool_response() -> Vec<Value> {
    let tool = json!([{"type": "tool_use", "id": "toolu_1", "name": "Bash",
                       "input": {"command": "ls"}}]);
    let one = |uuid: &str, sec, out| chunk("1", uuid, sec, out, "tool_use", &tool);
    vec![
        one("u_1a", 1, 6),
        one("u_1b", 2, 6),
        one("u_1c", 3, 185),
        json!({"type": "user", "timestamp": iso(4), "message": {"content": [
            {"type": "tool_result", "tool_use_id": "toolu_1", "content": "x"}]}}),
    ]
}

#[test]
fn main_and_subagent_rows_match_the_live_shape() {
    let fx = Fx::new();
    let mut main = tool_response();
    main.extend([reply("2", 5), closer(6)]);
    fx.session("s1", &main);
    fx.subagent("s1", "a1", "explore", &[sidechain(reply("sub", 8))]);
    fx.history("h1", "r1", &main);

    let report = fx.run(&[room("r1", &[claude("h1", "s1")])]);
    assert_eq!(report.rows_written, 3);
    assert_eq!((report.harnesses, report.transcripts), (1, 1));
    assert_eq!((report.incomplete, report.unreadable_files), (0, 0));

    let rows = fx.usage("h1");
    assert_eq!(fx.sources("h1"), ["msg_1", "msg_2", "msg_sub"]);
    assert!(
        rows.iter()
            .all(|r| r.harness_kind.as_deref() == Some("claude"))
    );
    assert!(
        rows.iter()
            .all(|r| r.harness_id == "h1" && r.room_id == "r1")
    );
    let stamps: Vec<i64> = rows.iter().map(|r| r.timestamp_ms).collect();
    assert_eq!(stamps, [at(3), at(5), at(8)]);
    assert!(rows[0].payload.contains("\"output\":185"));

    // The main rows are byte for byte what the live extractor builds.
    let mut extractor = ActionExtractor::new();
    let live: Vec<String> = main
        .iter()
        .flat_map(|r| extractor.ingest(r))
        .filter(|a| a.kind == action_kind::API_USAGE)
        .map(|a| a.payload)
        .collect();
    assert_eq!(live, [rows[0].payload.clone(), rows[1].payload.clone()]);
    let mut fold = ResponseFold::default();
    fold.push(&row_from_value(&sidechain(reply("sub", 8))).unwrap());
    let sub = api_usage_action(&fold.finish().unwrap(), Some(("a1", Some("explore"))));
    assert_eq!(rows[2].payload, sub.payload);
    let payload: Value = serde_json::from_str(&rows[2].payload).unwrap();
    assert_eq!(payload["agent_id"], "a1");
    assert_eq!(payload["agent_type"], "explore");
}

#[test]
fn an_archived_room_is_covered_and_a_second_run_changes_nothing() {
    let fx = Fx::new();
    let rows = [reply("1", 1), closer(2)];
    fx.session("s1", &rows);
    fx.history("h1", "r1", &rows);
    let mut archived = room("r1", &[claude("h1", "s1")]);
    archived.archived = Some(at(100));
    let rooms = [archived];

    assert_eq!(fx.run(&rooms).rows_written, 1);
    let before = format!(
        "{:?}",
        fx.db.recent_harness_actions_by_room("r1", -1, 100).unwrap()
    );
    let second = fx.run(&rooms);
    assert_eq!((second.rows_written, second.incomplete), (0, 0));
    let after = format!(
        "{:?}",
        fx.db.recent_harness_actions_by_room("r1", -1, 100).unwrap()
    );
    assert_eq!(before, after);
    assert_eq!(fx.outcome("h1").status, UsageRebuildStatus::Rebuilt);
}

#[test]
fn only_claude_harnesses_of_stored_and_living_rooms_get_rows() {
    let fx = Fx::new();
    for (session, id) in [("s1", "1"), ("s2", "2"), ("s3", "3"), ("s4", "4")] {
        fx.session(session, &[reply(id, 10)]);
    }
    // An opencode harness naming a Claude session, a closed harness of a
    // room that is not stored, and a harness of a room deleted mid-pass.
    fx.event("oc", "r1", 1);
    fx.history("gone", "r_gone", &[reply("2", 10)]);
    fx.event("dead", "r2", 1);
    fx.history("closed_dead", "r2", &[reply("4", 10)]);
    fx.event("live", "r1", 1);
    let rooms = [
        room(
            "r1",
            &[harness("oc", "opencode", Some("s1")), claude("live", "s1")],
        ),
        room("r2", &[claude("dead", "s3")]),
    ];

    let report = fx.run_alive(&rooms, &|r| r != "r2");
    assert_eq!(report.rows_written, 1);
    assert_eq!(fx.sources("live"), ["msg_1"]);
    for h in ["oc", "gone", "dead", "closed_dead"] {
        assert!(fx.usage(h).is_empty(), "{h}");
    }
    let saved: Vec<String> = fx
        .db
        .usage_rebuild_harnesses()
        .unwrap()
        .into_iter()
        .map(|r| r.harness_id)
        .collect();
    assert_eq!(saved, ["live"]);
}
