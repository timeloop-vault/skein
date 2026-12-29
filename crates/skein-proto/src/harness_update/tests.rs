//! Golden wire tests of `HarnessUpdate` (#939) and `StructuredStreamItem`.

use serde_json::{Value, json};

use super::*;
use crate::structured::{
    PendingQuestion, PermissionOption, QuestionItem, QuestionOption, QuestionOutcome,
    StructuredAttached, StructuredStreamItem,
};

fn pin<T>(value: &T, expected: &Value)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let v = serde_json::to_value(value).unwrap();
    assert_eq!(&v, expected);
    let back: T = serde_json::from_value(v).unwrap();
    assert_eq!(&back, value);
}

fn text(t: &str) -> ContentBlock {
    ContentBlock::Text { text: t.into() }
}

#[test]
fn message_chunks_pin_all_three_tags() {
    let chunk = MessageChunk {
        content: text("hi"),
        message_id: Some("m1".into()),
        parent_tool_call_id: None,
    };
    let body = json!({"content": {"type": "text", "text": "hi"}, "messageId": "m1"});
    for (u, tag) in [
        (
            HarnessUpdate::UserMessageChunk(chunk.clone()),
            "user_message_chunk",
        ),
        (
            HarnessUpdate::AgentMessageChunk(chunk.clone()),
            "agent_message_chunk",
        ),
        (
            HarnessUpdate::AgentThoughtChunk(chunk.clone()),
            "agent_thought_chunk",
        ),
    ] {
        let mut expected = body.clone();
        expected["sessionUpdate"] = json!(tag);
        pin(&u, &expected);
    }
}

#[test]
fn a_tool_call_pins_diff_content_parent_and_meta() {
    let u = HarnessUpdate::ToolCall(ToolCall {
        tool_call_id: "t1".into(),
        title: "Edit a.rs".into(),
        name: Some("Edit".into()),
        kind: ToolKind::Edit,
        status: ToolCallStatus::InProgress,
        content: vec![ToolCallContent::Diff {
            path: "/a.rs".into(),
            old_text: None,
            new_text: "x".into(),
        }],
        locations: vec![ToolCallLocation {
            path: "/a.rs".into(),
            line: Some(3),
        }],
        raw_input: Some(json!({"k": 1})),
        raw_output: None,
        parent_tool_call_id: Some("p1".into()),
        meta: Some(json!({"claudeCode": {"toolName": "Edit"}})),
    });
    pin(
        &u,
        &json!({
            "sessionUpdate": "tool_call", "toolCallId": "t1", "title": "Edit a.rs",
            "name": "Edit", "kind": "edit", "status": "in_progress",
            "content": [{"type": "diff", "path": "/a.rs", "newText": "x"}],
            "locations": [{"path": "/a.rs", "line": 3}],
            "rawInput": {"k": 1}, "parentToolCallId": "p1",
            "meta": {"claudeCode": {"toolName": "Edit"}}
        }),
    );
}

#[test]
fn a_bare_tool_call_takes_defaults() {
    let u: HarnessUpdate = serde_json::from_value(
        json!({"sessionUpdate": "tool_call", "toolCallId": "t", "title": "x"}),
    )
    .unwrap();
    let HarnessUpdate::ToolCall(c) = u else {
        panic!("not a tool call");
    };
    assert_eq!(c.kind, ToolKind::Other);
    assert_eq!(c.status, ToolCallStatus::Pending);
    assert!(c.content.is_empty() && c.locations.is_empty());
}

#[test]
fn a_tool_call_update_omits_absent_fields() {
    let bare = HarnessUpdate::ToolCallUpdate(ToolCallUpdate {
        tool_call_id: "t1".into(),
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
    });
    pin(
        &bare,
        &json!({"sessionUpdate": "tool_call_update", "toolCallId": "t1"}),
    );
    let full = HarnessUpdate::ToolCallUpdate(ToolCallUpdate {
        status: Some(ToolCallStatus::Completed),
        content: Some(vec![ToolCallContent::Content {
            content: text("out"),
        }]),
        ..match bare {
            HarnessUpdate::ToolCallUpdate(u) => u,
            _ => unreachable!(),
        }
    });
    pin(
        &full,
        &json!({
            "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed",
            "content": [{"type": "content", "content": {"type": "text", "text": "out"}}]
        }),
    );
}

#[test]
fn plan_commands_mode_and_usage_pin_their_forms() {
    pin(
        &HarnessUpdate::Plan {
            entries: vec![PlanEntry {
                content: "do".into(),
                priority: PlanPriority::High,
                status: PlanStatus::InProgress,
            }],
        },
        &json!({"sessionUpdate": "plan",
            "entries": [{"content": "do", "priority": "high", "status": "in_progress"}]}),
    );
    pin(
        &HarnessUpdate::AvailableCommandsUpdate {
            available_commands: vec![AvailableCommand {
                name: "compact".into(),
                description: "d".into(),
                input_hint: Some("what".into()),
            }],
        },
        &json!({"sessionUpdate": "available_commands_update", "availableCommands":
            [{"name": "compact", "description": "d", "inputHint": "what"}]}),
    );
    pin(
        &HarnessUpdate::CurrentModeUpdate {
            current_mode_id: "plan".into(),
        },
        &json!({"sessionUpdate": "current_mode_update", "currentModeId": "plan"}),
    );
    pin(
        &HarnessUpdate::UsageUpdate {
            used: 10,
            size: 200,
            cost: Some(Cost {
                amount: 0.5,
                currency: "USD".into(),
            }),
        },
        &json!({"sessionUpdate": "usage_update", "used": 10, "size": 200,
            "cost": {"amount": 0.5, "currency": "USD"}}),
    );
    pin(
        &HarnessUpdate::UsageUpdate {
            used: 1,
            size: 2,
            cost: None,
        },
        &json!({"sessionUpdate": "usage_update", "used": 1, "size": 2}),
    );
}

#[test]
fn skeins_own_updates_and_unknown_pin_their_forms() {
    pin(
        &HarnessUpdate::TurnEnded {
            stop_reason: "end_turn".into(),
        },
        &json!({"sessionUpdate": "turn_ended", "stopReason": "end_turn"}),
    );
    pin(
        &HarnessUpdate::PermissionRequest {
            dialog: PendingDialog {
                request_id: json!(7),
                tool_call_id: "t".into(),
                title: None,
                tool_name: None,
                agent_id: None,
                agent_type: None,
                opened_at_ms: 9,
                options: vec![PermissionOption {
                    option_id: "o".into(),
                    name: "Allow".into(),
                    kind: "allow_once".into(),
                }],
            },
        },
        &json!({"sessionUpdate": "permission_request", "dialog": {
            "requestId": 7, "toolCallId": "t", "openedAtMs": 9,
            "options": [{"optionId": "o", "name": "Allow", "kind": "allow_once"}]}}),
    );
    pin(
        &HarnessUpdate::PermissionResolved {
            request_id: json!("r"),
        },
        &json!({"sessionUpdate": "permission_resolved", "requestId": "r"}),
    );
    pin(
        &HarnessUpdate::QuestionRequest {
            question: PendingQuestion {
                id: "q_7".into(),
                harness_id: "h".into(),
                room_id: "r".into(),
                tool_call_id: "t".into(),
                agent_id: None,
                agent_type: None,
                opened_at_ms: 9,
                questions: vec![QuestionItem {
                    header: None,
                    question: "Which?".into(),
                    multi_select: false,
                    options: vec![QuestionOption {
                        label: "A".into(),
                        description: None,
                        preview: None,
                    }],
                }],
            },
        },
        &json!({"sessionUpdate": "question_request", "question": {
            "id": "q_7", "harnessId": "h", "roomId": "r", "toolCallId": "t",
            "openedAtMs": 9,
            "questions": [{"question": "Which?", "multiSelect": false,
                           "options": [{"label": "A"}]}]}}),
    );
    for (outcome, wire) in [
        (QuestionOutcome::Answered, "answered"),
        (QuestionOutcome::Declined, "declined"),
        (QuestionOutcome::Withdrawn, "withdrawn"),
    ] {
        pin(
            &HarnessUpdate::QuestionResolved {
                id: "q_7".into(),
                outcome,
            },
            &json!({"sessionUpdate": "question_resolved", "id": "q_7", "outcome": wire}),
        );
    }
    pin(
        &HarnessUpdate::FormDeclined {
            message: "Retry?".into(),
        },
        &json!({"sessionUpdate": "form_declined", "message": "Retry?"}),
    );
    pin(
        &HarnessUpdate::Unknown {
            tag: "plan_update".into(),
            raw: json!({"sessionUpdate": "plan_update", "x": 1}),
        },
        &json!({"sessionUpdate": "unknown", "tag": "plan_update",
            "raw": {"sessionUpdate": "plan_update", "x": 1}}),
    );
}

#[test]
fn config_option_update_pins_its_wire_form() {
    pin(
        &HarnessUpdate::ConfigOptionUpdate {
            config_options: vec![
                ConfigOption {
                    id: "model".into(),
                    name: "Model".into(),
                    description: Some("AI model to use".into()),
                    category: Some("model".into()),
                    current_value: "opus".into(),
                    options: vec![ConfigOptionValue {
                        value: "sonnet".into(),
                        name: "Sonnet 5.5".into(),
                        description: Some("Most efficient for simpler tasks".into()),
                    }],
                },
                ConfigOption {
                    id: "mode".into(),
                    name: "Mode".into(),
                    description: None,
                    category: None,
                    current_value: "default".into(),
                    options: vec![ConfigOptionValue {
                        value: "default".into(),
                        name: "Default".into(),
                        description: None,
                    }],
                },
            ],
        },
        &json!({"sessionUpdate": "config_option_update", "configOptions": [
            {"id": "model", "name": "Model", "description": "AI model to use",
             "category": "model", "currentValue": "opus",
             "options": [{"value": "sonnet", "name": "Sonnet 5.5",
                          "description": "Most efficient for simpler tasks"}]},
            {"id": "mode", "name": "Mode", "currentValue": "default",
             "options": [{"value": "default", "name": "Default"}]}]}),
    );
}

#[test]
fn content_blocks_pin_their_forms() {
    pin(
        &ContentBlock::Image {
            data: "d".into(),
            mime_type: "image/png".into(),
            uri: None,
            size: None,
        },
        &json!({"type": "image", "data": "d", "mimeType": "image/png"}),
    );
    pin(
        &ContentBlock::Image {
            data: String::new(),
            mime_type: "image/png".into(),
            uri: None,
            size: Some(3),
        },
        &json!({"type": "image", "data": "", "mimeType": "image/png", "size": 3}),
    );
    pin(
        &ContentBlock::Audio {
            data: "d".into(),
            mime_type: "audio/wav".into(),
        },
        &json!({"type": "audio", "data": "d", "mimeType": "audio/wav"}),
    );
    pin(
        &ContentBlock::ResourceLink {
            name: "n".into(),
            uri: "file:///a".into(),
            description: None,
            mime_type: Some("text/plain".into()),
            size: Some(4),
            title: None,
        },
        &json!({"type": "resource_link", "name": "n", "uri": "file:///a",
            "mimeType": "text/plain", "size": 4}),
    );
    pin(
        &ContentBlock::Resource {
            resource: json!({"uri": "u"}),
        },
        &json!({"type": "resource", "resource": {"uri": "u"}}),
    );
    pin(
        &ContentBlock::Unknown { raw: json!(1) },
        &json!({"type": "unknown", "raw": 1}),
    );
    pin(
        &ToolCallContent::Terminal {
            terminal_id: "term".into(),
        },
        &json!({"type": "terminal", "terminalId": "term"}),
    );
    pin(
        &ToolCallContent::Unknown { raw: json!(null) },
        &json!({"type": "unknown", "raw": null}),
    );
}

#[test]
fn tool_kinds_use_acp_spellings() {
    pin(&ToolKind::SwitchMode, &json!("switch_mode"));
    pin(&ToolKind::Move, &json!("move"));
    pin(&ToolCallStatus::InProgress, &json!("in_progress"));
}

#[test]
fn stream_items_pin_each_variant() {
    pin(
        &StructuredStreamItem::Attached {
            session_id: Some("s".into()),
            running: true,
            truncated: false,
        },
        &json!({"kind": "attached", "sessionId": "s", "running": true, "truncated": false}),
    );
    pin(
        &StructuredStreamItem::Attached {
            session_id: None,
            running: false,
            truncated: true,
        },
        &json!({"kind": "attached", "sessionId": null, "running": false, "truncated": true}),
    );
    pin(
        &StructuredStreamItem::Started {
            seq: 3,
            session_id: "s".into(),
        },
        &json!({"kind": "started", "seq": 3, "sessionId": "s"}),
    );
    pin(
        &StructuredStreamItem::Update {
            seq: 4,
            update: HarnessUpdate::TurnEnded {
                stop_reason: "cancelled".into(),
            },
        },
        &json!({"kind": "update", "seq": 4,
            "update": {"sessionUpdate": "turn_ended", "stopReason": "cancelled"}}),
    );
    pin(
        &StructuredStreamItem::Ended {
            seq: 5,
            reason: "exited".into(),
        },
        &json!({"kind": "ended", "seq": 5, "reason": "exited"}),
    );
    pin(&StructuredStreamItem::Live, &json!({"kind": "live"}));
    pin(
        &StructuredAttached { attach_id: 9 },
        &json!({"attachId": 9}),
    );
}
