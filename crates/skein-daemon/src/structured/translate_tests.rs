use serde_json::{Value, json};
use skein_proto::harness_update::{
    AvailableCommand, ContentBlock, Cost, HarnessUpdate, MessageChunk, PlanEntry, PlanPriority,
    PlanStatus, ToolCall, ToolCallContent, ToolCallLocation, ToolCallStatus, ToolCallUpdate,
    ToolKind,
};

use super::translate;

fn tr(update: &Value) -> HarnessUpdate {
    let tag = update["sessionUpdate"].as_str().unwrap_or_default();
    translate(tag, update)
}

fn text(s: &str) -> ContentBlock {
    ContentBlock::Text { text: s.to_owned() }
}

fn unknown(update: &Value) -> HarnessUpdate {
    HarnessUpdate::Unknown {
        tag: update["sessionUpdate"].as_str().unwrap().to_owned(),
        raw: update.clone(),
    }
}

fn chunk_of(block: &Value) -> ContentBlock {
    match tr(&json!({"sessionUpdate": "agent_message_chunk", "content": block})) {
        HarnessUpdate::AgentMessageChunk(c) => c.content,
        other => panic!("not a chunk: {other:?}"),
    }
}

// ---- message chunks ----

#[test]
fn message_chunks_carry_text_and_message_id() {
    for tag in [
        "user_message_chunk",
        "agent_message_chunk",
        "agent_thought_chunk",
    ] {
        let got = translate(
            tag,
            &json!({"sessionUpdate": tag, "content": {"type": "text", "text": "hi"}, "messageId": "m1"}),
        );
        let c = MessageChunk {
            content: text("hi"),
            message_id: Some("m1".into()),
            parent_tool_call_id: None,
        };
        let want = match tag {
            "user_message_chunk" => HarnessUpdate::UserMessageChunk(c),
            "agent_message_chunk" => HarnessUpdate::AgentMessageChunk(c),
            _ => HarnessUpdate::AgentThoughtChunk(c),
        };
        assert_eq!(got, want, "{tag}");
    }
}

#[test]
fn chunk_without_message_id_and_with_parent_tool_use_id() {
    let got = tr(&json!({
        "sessionUpdate": "agent_message_chunk",
        "content": {"type": "text", "text": "x"},
        "_meta": {"claudeCode": {"parentToolUseId": "toolu_1"}}
    }));
    assert_eq!(
        got,
        HarnessUpdate::AgentMessageChunk(MessageChunk {
            content: text("x"),
            message_id: None,
            parent_tool_call_id: Some("toolu_1".into()),
        })
    );
}

// ---- content blocks ----

#[test]
fn image_block() {
    assert_eq!(
        chunk_of(
            &json!({"type": "image", "data": "AAA", "mimeType": "image/png", "uri": "file:///a.png", "annotations": {"audience": ["user"]}})
        ),
        ContentBlock::Image {
            data: "AAA".into(),
            mime_type: "image/png".into(),
            uri: Some("file:///a.png".into()),
            size: None,
        }
    );
    assert_eq!(
        chunk_of(&json!({"type": "image", "data": "AAA", "mimeType": "image/png"})),
        ContentBlock::Image {
            data: "AAA".into(),
            mime_type: "image/png".into(),
            uri: None,
            size: None,
        }
    );
}

#[test]
fn audio_block() {
    assert_eq!(
        chunk_of(
            &json!({"type": "audio", "data": "BBB", "mimeType": "audio/wav", "annotations": null})
        ),
        ContentBlock::Audio {
            data: "BBB".into(),
            mime_type: "audio/wav".into(),
        }
    );
}

#[test]
fn resource_link_block_with_and_without_optionals() {
    assert_eq!(
        chunk_of(&json!({
            "type": "resource_link", "name": "n", "uri": "file:///f",
            "description": "d", "mimeType": "text/plain", "size": 42, "title": "T"
        })),
        ContentBlock::ResourceLink {
            name: "n".into(),
            uri: "file:///f".into(),
            description: Some("d".into()),
            mime_type: Some("text/plain".into()),
            size: Some(42),
            title: Some("T".into()),
        }
    );
    assert_eq!(
        chunk_of(&json!({"type": "resource_link", "name": "n", "uri": "u"})),
        ContentBlock::ResourceLink {
            name: "n".into(),
            uri: "u".into(),
            description: None,
            mime_type: None,
            size: None,
            title: None,
        }
    );
}

#[test]
fn resource_block_kept_as_sent() {
    let res = json!({"uri": "file:///f", "text": "body", "mimeType": "text/plain"});
    assert_eq!(
        chunk_of(&json!({"type": "resource", "resource": res})),
        ContentBlock::Resource { resource: res }
    );
}

#[test]
fn unrecognised_or_malformed_block_is_unknown_raw() {
    let hologram = json!({"type": "hologram", "depth": 3});
    assert_eq!(chunk_of(&hologram), ContentBlock::Unknown { raw: hologram });
    let bad_text = json!({"type": "text"});
    assert_eq!(chunk_of(&bad_text), ContentBlock::Unknown { raw: bad_text });
}

// ---- tool_call ----

#[test]
fn tool_call_full() {
    let meta = json!({"claudeCode": {"toolName": "Edit", "parentToolUseId": "toolu_p"}});
    let got = tr(&json!({
        "sessionUpdate": "tool_call",
        "toolCallId": "t1",
        "title": "Edit a.rs",
        "name": "Edit",
        "kind": "edit",
        "status": "in_progress",
        "content": [
            {"type": "diff", "path": "a.rs", "oldText": "old", "newText": "new"},
            {"type": "diff", "path": "b.rs", "newText": "fresh"},
            {"type": "content", "content": {"type": "text", "text": "done"}},
            {"type": "terminal", "terminalId": "term1"}
        ],
        "locations": [{"path": "a.rs", "line": 7}, {"path": "b.rs"}],
        "rawInput": {"file_path": "a.rs"},
        "rawOutput": {"ok": true},
        "_meta": meta
    }));
    assert_eq!(
        got,
        HarnessUpdate::ToolCall(ToolCall {
            tool_call_id: "t1".into(),
            title: "Edit a.rs".into(),
            name: Some("Edit".into()),
            kind: ToolKind::Edit,
            status: ToolCallStatus::InProgress,
            content: vec![
                ToolCallContent::Diff {
                    path: "a.rs".into(),
                    old_text: Some("old".into()),
                    new_text: "new".into(),
                },
                ToolCallContent::Diff {
                    path: "b.rs".into(),
                    old_text: None,
                    new_text: "fresh".into(),
                },
                ToolCallContent::Content {
                    content: text("done")
                },
                ToolCallContent::Terminal {
                    terminal_id: "term1".into()
                },
            ],
            locations: vec![
                ToolCallLocation {
                    path: "a.rs".into(),
                    line: Some(7)
                },
                ToolCallLocation {
                    path: "b.rs".into(),
                    line: None
                },
            ],
            raw_input: Some(json!({"file_path": "a.rs"})),
            raw_output: Some(json!({"ok": true})),
            parent_tool_call_id: Some("toolu_p".into()),
            meta: Some(meta),
        })
    );
}

#[test]
fn tool_call_minimal_defaults() {
    assert_eq!(
        tr(&json!({"sessionUpdate": "tool_call", "toolCallId": "t", "title": "T"})),
        HarnessUpdate::ToolCall(ToolCall {
            tool_call_id: "t".into(),
            title: "T".into(),
            name: None,
            kind: ToolKind::Other,
            status: ToolCallStatus::Pending,
            content: vec![],
            locations: vec![],
            raw_input: None,
            raw_output: None,
            parent_tool_call_id: None,
            meta: None,
        })
    );
}

#[test]
fn tool_call_unrecognised_kind_and_status_fall_back() {
    let got = tr(&json!({
        "sessionUpdate": "tool_call", "toolCallId": "t", "title": "T",
        "kind": "teleport", "status": "exploded"
    }));
    let HarnessUpdate::ToolCall(c) = got else {
        panic!("not a tool call");
    };
    assert_eq!(c.kind, ToolKind::Other);
    assert_eq!(c.status, ToolCallStatus::Pending);
}

#[test]
fn tool_call_every_kind_and_status_parses() {
    let kinds = [
        ("read", ToolKind::Read),
        ("edit", ToolKind::Edit),
        ("delete", ToolKind::Delete),
        ("move", ToolKind::Move),
        ("search", ToolKind::Search),
        ("execute", ToolKind::Execute),
        ("think", ToolKind::Think),
        ("fetch", ToolKind::Fetch),
        ("switch_mode", ToolKind::SwitchMode),
        ("other", ToolKind::Other),
    ];
    for (s, k) in kinds {
        let HarnessUpdate::ToolCall(c) =
            tr(&json!({"sessionUpdate": "tool_call", "toolCallId": "t", "kind": s}))
        else {
            panic!()
        };
        assert_eq!(c.kind, k, "{s}");
    }
    let statuses = [
        ("pending", ToolCallStatus::Pending),
        ("in_progress", ToolCallStatus::InProgress),
        ("completed", ToolCallStatus::Completed),
        ("failed", ToolCallStatus::Failed),
    ];
    for (s, st) in statuses {
        let HarnessUpdate::ToolCall(c) =
            tr(&json!({"sessionUpdate": "tool_call", "toolCallId": "t", "status": s}))
        else {
            panic!()
        };
        assert_eq!(c.status, st, "{s}");
    }
}

#[test]
fn tool_call_unrecognised_content_types_are_unknown_items() {
    let session = json!({"type": "session", "id": "s"});
    let bad_diff = json!({"type": "diff", "path": "a"});
    let bare_content = json!({"type": "content"});
    let no_type = json!({"x": 1});
    let HarnessUpdate::ToolCall(c) = tr(&json!({
        "sessionUpdate": "tool_call", "toolCallId": "t", "title": "T",
        "content": [session, bad_diff, bare_content, no_type,
            {"type": "content", "content": {"type": "hologram"}}]
    })) else {
        panic!()
    };
    assert_eq!(
        c.content,
        vec![
            ToolCallContent::Unknown { raw: session },
            ToolCallContent::Unknown { raw: bad_diff },
            ToolCallContent::Unknown { raw: bare_content },
            ToolCallContent::Unknown { raw: no_type },
            // The nested block degrades on its own.
            ToolCallContent::Content {
                content: ContentBlock::Unknown {
                    raw: json!({"type": "hologram"})
                }
            },
        ]
    );
}

#[test]
fn tool_call_missing_id_or_bad_locations_is_unknown() {
    let no_id = json!({"sessionUpdate": "tool_call", "title": "T"});
    assert_eq!(tr(&no_id), unknown(&no_id));
    let bad_loc = json!({
        "sessionUpdate": "tool_call", "toolCallId": "t",
        "locations": [{"line": 3}]
    });
    assert_eq!(tr(&bad_loc), unknown(&bad_loc));
}

// ---- tool_call_update ----

fn empty_update(id: &str) -> ToolCallUpdate {
    ToolCallUpdate {
        tool_call_id: id.into(),
        title: None,
        name: None,
        kind: None,
        status: None,
        content: None,
        locations: None,
        raw_input: None,
        raw_output: None,
        parent_tool_call_id: None,
        meta: None,
    }
}

#[test]
fn tool_call_update_only_id() {
    assert_eq!(
        tr(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "t"})),
        HarnessUpdate::ToolCallUpdate(empty_update("t"))
    );
}

#[test]
fn tool_call_update_explicit_nulls_are_none() {
    assert_eq!(
        tr(&json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "t",
            "title": null, "name": null, "kind": null, "status": null,
            "content": null, "locations": null, "rawInput": null,
            "rawOutput": null, "_meta": null
        })),
        HarnessUpdate::ToolCallUpdate(empty_update("t"))
    );
}

#[test]
fn tool_call_update_completed_replaces_content() {
    assert_eq!(
        tr(&json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "t",
            "status": "completed", "kind": "execute", "title": "ls",
            "content": [{"type": "content", "content": {"type": "text", "text": "out"}}],
            "locations": [],
            "rawOutput": "out"
        })),
        HarnessUpdate::ToolCallUpdate(ToolCallUpdate {
            title: Some("ls".into()),
            kind: Some(ToolKind::Execute),
            status: Some(ToolCallStatus::Completed),
            content: Some(vec![ToolCallContent::Content {
                content: text("out")
            }]),
            locations: Some(vec![]),
            raw_output: Some(json!("out")),
            ..empty_update("t")
        })
    );
}

#[test]
fn tool_call_update_unrecognised_kind_and_status_are_none() {
    assert_eq!(
        tr(&json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "t",
            "kind": "teleport", "status": "exploded"
        })),
        HarnessUpdate::ToolCallUpdate(empty_update("t"))
    );
}

#[test]
fn tool_call_update_meta_and_parent() {
    let meta = json!({"claudeCode": {"parentToolUseId": "p", "toolName": "Bash"}});
    assert_eq!(
        tr(&json!({"sessionUpdate": "tool_call_update", "toolCallId": "t", "_meta": meta})),
        HarnessUpdate::ToolCallUpdate(ToolCallUpdate {
            parent_tool_call_id: Some("p".into()),
            meta: Some(meta),
            ..empty_update("t")
        })
    );
}

#[test]
fn tool_call_update_without_id_is_unknown() {
    let u = json!({"sessionUpdate": "tool_call_update", "status": "completed"});
    assert_eq!(tr(&u), unknown(&u));
}

// ---- plan ----

#[test]
fn plan_all_priorities_and_statuses() {
    let got = tr(&json!({
        "sessionUpdate": "plan",
        "entries": [
            {"content": "a", "priority": "high", "status": "pending"},
            {"content": "b", "priority": "medium", "status": "in_progress"},
            {"content": "c", "priority": "low", "status": "completed"}
        ]
    }));
    let e = |c: &str, priority, status| PlanEntry {
        content: c.into(),
        priority,
        status,
    };
    assert_eq!(
        got,
        HarnessUpdate::Plan {
            entries: vec![
                e("a", PlanPriority::High, PlanStatus::Pending),
                e("b", PlanPriority::Medium, PlanStatus::InProgress),
                e("c", PlanPriority::Low, PlanStatus::Completed),
            ]
        }
    );
}

#[test]
fn plan_empty_entries() {
    assert_eq!(
        tr(&json!({"sessionUpdate": "plan", "entries": []})),
        HarnessUpdate::Plan { entries: vec![] }
    );
}

#[test]
fn plan_entry_with_unrecognised_status_makes_whole_update_unknown() {
    let u = json!({
        "sessionUpdate": "plan",
        "entries": [
            {"content": "a", "priority": "high", "status": "pending"},
            {"content": "b", "priority": "high", "status": "cancelled"}
        ]
    });
    assert_eq!(tr(&u), unknown(&u));
}

// ---- commands, mode, usage ----

#[test]
fn available_commands_with_hint_without_and_null_input() {
    let got = tr(&json!({
        "sessionUpdate": "available_commands_update",
        "availableCommands": [
            {"name": "compact", "description": "shrink", "input": {"hint": "focus"}},
            {"name": "help", "description": "list"},
            {"name": "clear", "description": "wipe", "input": null},
            {"name": "bare", "description": "x", "input": {}}
        ]
    }));
    let c = |n: &str, d: &str, h: Option<&str>| AvailableCommand {
        name: n.into(),
        description: d.into(),
        input_hint: h.map(Into::into),
    };
    assert_eq!(
        got,
        HarnessUpdate::AvailableCommandsUpdate {
            available_commands: vec![
                c("compact", "shrink", Some("focus")),
                c("help", "list", None),
                c("clear", "wipe", None),
                c("bare", "x", None),
            ]
        }
    );
}

#[test]
fn current_mode_update() {
    assert_eq!(
        tr(&json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"})),
        HarnessUpdate::CurrentModeUpdate {
            current_mode_id: "plan".into()
        }
    );
}

#[test]
fn config_option_update_keeps_select_entries_and_drops_the_agent() {
    let got = tr(
        &json!({"sessionUpdate": "config_option_update", "configOptions": [
            {"id": "agent", "name": "Agent", "currentValue": "x",
             "options": [{"value": "x", "name": "X"}]},
            {"id": "mode", "name": "Mode", "type": "select", "currentValue": "plan",
             "options": [{"value": "plan", "name": "Plan"}]},
            {"id": "flag", "name": "Flag", "type": "boolean", "currentValue": "on", "options": []}
        ]}),
    );
    let HarnessUpdate::ConfigOptionUpdate { config_options } = got else {
        panic!("{got:?}");
    };
    assert_eq!(config_options.len(), 1);
    assert_eq!(config_options[0].id, "mode");
}

#[test]
fn config_option_update_without_an_array_is_unknown() {
    let u = json!({"sessionUpdate": "config_option_update"});
    assert_eq!(
        tr(&u),
        HarnessUpdate::Unknown {
            tag: "config_option_update".into(),
            raw: u
        }
    );
}

#[test]
fn config_option_update_with_an_empty_list_is_unknown() {
    let u = json!({"sessionUpdate": "config_option_update", "configOptions": []});
    assert_eq!(
        tr(&u),
        HarnessUpdate::Unknown {
            tag: "config_option_update".into(),
            raw: u
        }
    );
}

#[test]
fn usage_update_with_and_without_cost() {
    assert_eq!(
        tr(&json!({"sessionUpdate": "usage_update", "used": 100, "size": 200_000})),
        HarnessUpdate::UsageUpdate {
            used: 100,
            size: 200_000,
            cost: None
        }
    );
    assert_eq!(
        tr(&json!({
            "sessionUpdate": "usage_update", "used": 1, "size": 2,
            "cost": {"amount": 0.5, "currency": "USD"}
        })),
        HarnessUpdate::UsageUpdate {
            used: 1,
            size: 2,
            cost: Some(Cost {
                amount: 0.5,
                currency: "USD".into()
            }),
        }
    );
}

// ---- pass-through ----

#[test]
fn unmodelled_tags_pass_through_raw() {
    for tag in [
        "plan_update",
        "session_info_update",
        "notice",
        "subagent_update",
        "made_up_tag",
    ] {
        let u = json!({"sessionUpdate": tag, "anything": [1, 2], "nested": {"a": null}});
        assert_eq!(
            translate(tag, &u),
            HarnessUpdate::Unknown {
                tag: tag.into(),
                raw: u.clone()
            },
            "{tag}"
        );
    }
}

// ---- malformed ----

#[test]
fn known_tag_with_bad_required_fields_is_unknown_with_raw_input() {
    let cases = [
        json!({"sessionUpdate": "agent_message_chunk"}),
        json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "x"}, "messageId": 5}),
        json!({"sessionUpdate": "agent_thought_chunk", "content": "plain string", "messageId": []}),
        json!({"sessionUpdate": "usage_update", "used": "many", "size": 1}),
        json!({"sessionUpdate": "usage_update", "used": 1}),
        json!({"sessionUpdate": "usage_update", "used": -1, "size": 1}),
        json!({"sessionUpdate": "current_mode_update"}),
        json!({"sessionUpdate": "current_mode_update", "currentModeId": 3}),
        json!({"sessionUpdate": "plan"}),
        json!({"sessionUpdate": "plan", "entries": "none"}),
        json!({"sessionUpdate": "available_commands_update"}),
        json!({"sessionUpdate": "available_commands_update", "availableCommands": [{"description": "no name"}]}),
        json!({"sessionUpdate": "tool_call", "toolCallId": 7}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "t", "content": "not a list"}),
    ];
    for u in cases {
        assert_eq!(tr(&u), unknown(&u), "{u}");
    }
}

#[test]
// NOTE: a JSON array is NOT rejected for every tag (serde derives accept a
// sequence for a struct, so `[1]` reads as a chunk with content `1`); ACP
// always sends objects, so only scalars are pinned here.
fn non_object_update_never_panics() {
    for v in [json!(null), json!("str"), json!(3)] {
        for tag in [
            "agent_message_chunk",
            "tool_call",
            "plan",
            "usage_update",
            "x",
        ] {
            assert_eq!(
                translate(tag, &v),
                HarnessUpdate::Unknown {
                    tag: tag.into(),
                    raw: v.clone()
                }
            );
        }
    }
}
