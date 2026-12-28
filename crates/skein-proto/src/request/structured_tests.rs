//! Golden wire tests of the structured-mode group (#937): the request forms,
//! the answer outcomes, `PendingDialog` and `PendingQuestion`. Changing any of these
//! changes what a client sends or reads.

use serde_json::json;

use super::*;
use crate::structured::{
    PendingDialog, PendingQuestion, PermissionAnswer, PermissionOption, QuestionAnswer,
    QuestionItem, QuestionOption, QuestionReply,
};

fn round_trip(r: &Request) -> serde_json::Value {
    let v = serde_json::to_value(r).unwrap();
    let back: Request = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), v);
    v
}

#[test]
fn the_permissions_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::Permissions {
        harness_id: "h".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {"type": "permissions", "harnessId": "h"}})
    );
    assert_eq!(req.name(), "structured.permissions");
}

#[test]
fn the_attach_and_detach_requests_pin_their_wire_forms() {
    let attach = Request::Structured(StructuredRequest::Attach {
        harness_id: "h".into(),
    });
    assert_eq!(
        round_trip(&attach),
        json!({"group": "structured", "request": {"type": "attach", "harnessId": "h"}})
    );
    assert_eq!(attach.name(), "structured.attach");
    let detach = Request::Structured(StructuredRequest::Detach {
        harness_id: "h".into(),
        attach_id: 5,
    });
    assert_eq!(
        round_trip(&detach),
        json!({"group": "structured", "request": {
            "type": "detach", "harnessId": "h", "attachId": 5}})
    );
    assert_eq!(detach.name(), "structured.detach");
}

#[test]
fn the_cancel_turn_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::CancelTurn {
        harness_id: "h".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {"type": "cancelTurn", "harnessId": "h"}})
    );
    assert_eq!(req.name(), "structured.cancelTurn");
}

#[test]
fn the_set_config_option_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::SetConfigOption {
        harness_id: "h".into(),
        config_id: "model".into(),
        value: "opus".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {
            "type": "setConfigOption", "harnessId": "h",
            "configId": "model", "value": "opus"}})
    );
    assert_eq!(req.name(), "structured.setConfigOption");
}

#[test]
fn the_folder_trust_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::FolderTrust {
        harness_id: "h".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {"type": "folderTrust", "harnessId": "h"}})
    );
    assert_eq!(req.name(), "structured.folderTrust");
}

#[test]
fn the_folder_trust_accept_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::FolderTrustAccept {
        harness_id: "h".into(),
        token: "ab12".into(),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {
            "type": "folderTrustAccept", "harnessId": "h", "token": "ab12"}})
    );
    assert_eq!(req.name(), "structured.folderTrustAccept");
}

#[test]
fn the_trusted_folders_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::TrustedFolders);
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {"type": "trustedFolders"}})
    );
    assert_eq!(req.name(), "structured.trustedFolders");
}

#[test]
fn the_trusted_folder_remove_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::TrustedFolderRemove { key: "k".into() });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {"type": "trustedFolderRemove", "key": "k"}})
    );
    assert_eq!(req.name(), "structured.trustedFolderRemove");
}

#[test]
fn the_permission_answer_request_pins_both_outcome_forms() {
    let selected = Request::Structured(StructuredRequest::PermissionAnswer {
        harness_id: "h".into(),
        request_id: json!(7),
        outcome: PermissionAnswer::Selected {
            option_id: "allow".into(),
        },
    });
    assert_eq!(
        round_trip(&selected),
        json!({"group": "structured", "request": {
            "type": "permissionAnswer", "harnessId": "h", "requestId": 7,
            "outcome": {"outcome": "selected", "optionId": "allow"}}})
    );
    assert_eq!(selected.name(), "structured.permissionAnswer");

    let cancelled = Request::Structured(StructuredRequest::PermissionAnswer {
        harness_id: "h".into(),
        request_id: json!("7"),
        outcome: PermissionAnswer::Cancelled,
    });
    assert_eq!(
        round_trip(&cancelled),
        json!({"group": "structured", "request": {
            "type": "permissionAnswer", "harnessId": "h", "requestId": "7",
            "outcome": {"outcome": "cancelled"}}})
    );
}

#[test]
fn a_request_id_is_echoed_as_a_string_or_a_number_and_stays_distinct() {
    let parse = |id: serde_json::Value| -> serde_json::Value {
        let req: Request = serde_json::from_value(json!({
            "group": "structured",
            "request": {"type": "permissionAnswer", "harnessId": "h", "requestId": id,
                "outcome": {"outcome": "cancelled"}}
        }))
        .unwrap();
        let Request::Structured(StructuredRequest::PermissionAnswer { request_id, .. }) = req
        else {
            panic!("not a permission answer");
        };
        request_id
    };
    assert_eq!(parse(json!(7)), json!(7));
    assert_eq!(parse(json!("7")), json!("7"));
    assert_ne!(parse(json!(7)), parse(json!("7")));
}

#[test]
fn an_unknown_outcome_or_command_is_refused() {
    let outcome = serde_json::from_value::<Request>(json!({
        "group": "structured",
        "request": {"type": "permissionAnswer", "harnessId": "h", "requestId": 1,
            "outcome": {"outcome": "always"}}
    }));
    assert!(outcome.is_err());
    let command = serde_json::from_value::<Request>(json!({
        "group": "structured", "request": {"type": "approveAll", "harnessId": "h"}
    }));
    assert!(command.is_err());
}

fn option(id: &str) -> PermissionOption {
    PermissionOption {
        option_id: id.into(),
        name: "Allow".into(),
        kind: "allow_once".into(),
    }
}

#[test]
fn a_pending_dialog_with_every_field_pins_its_wire_form() {
    let dialog = PendingDialog {
        request_id: json!(3),
        tool_call_id: "tc".into(),
        title: Some("Run ls".into()),
        tool_name: Some("Bash".into()),
        agent_id: Some("abc".into()),
        agent_type: Some("explore".into()),
        opened_at_ms: 1_700_000_000_000,
        options: vec![option("allow")],
    };
    let v = serde_json::to_value(&dialog).unwrap();
    assert_eq!(
        v,
        json!({
            "requestId": 3, "toolCallId": "tc", "title": "Run ls", "toolName": "Bash",
            "agentId": "abc", "agentType": "explore", "openedAtMs": 1_700_000_000_000_i64,
            "options": [{"optionId": "allow", "name": "Allow", "kind": "allow_once"}]
        })
    );
    assert_eq!(serde_json::from_value::<PendingDialog>(v).unwrap(), dialog);
}

#[test]
fn a_pending_dialog_omits_its_absent_optional_fields() {
    let dialog = PendingDialog {
        request_id: json!("r-1"),
        tool_call_id: "tc".into(),
        title: None,
        tool_name: None,
        agent_id: None,
        agent_type: None,
        opened_at_ms: 5,
        options: Vec::new(),
    };
    let v = serde_json::to_value(&dialog).unwrap();
    assert_eq!(
        v,
        json!({"requestId": "r-1", "toolCallId": "tc", "openedAtMs": 5, "options": []})
    );
    for absent in ["title", "toolName", "agentId", "agentType"] {
        assert!(v.get(absent).is_none(), "{absent} must be omitted: {v}");
    }
    assert_eq!(serde_json::from_value::<PendingDialog>(v).unwrap(), dialog);
}

#[test]
fn a_pending_dialog_echoes_a_string_and_a_number_request_id_unchanged() {
    for id in [json!("7"), json!(7)] {
        let dialog = PendingDialog {
            request_id: id.clone(),
            tool_call_id: "tc".into(),
            title: None,
            tool_name: None,
            agent_id: None,
            agent_type: None,
            opened_at_ms: 0,
            options: Vec::new(),
        };
        let v = serde_json::to_value(&dialog).unwrap();
        assert_eq!(v["requestId"], id);
        let back: PendingDialog = serde_json::from_value(v).unwrap();
        assert_eq!(back.request_id, id);
    }
}

#[test]
fn the_questions_request_pins_its_wire_form() {
    let req = Request::Structured(StructuredRequest::Questions {
        harness_id: Some("h".into()),
    });
    assert_eq!(
        round_trip(&req),
        json!({"group": "structured", "request": {"type": "questions", "harnessId": "h"}})
    );
    assert_eq!(req.name(), "structured.questions");

    let every = Request::Structured(StructuredRequest::Questions { harness_id: None });
    assert_eq!(
        round_trip(&every),
        json!({"group": "structured", "request": {"type": "questions"}})
    );
}

#[test]
fn the_question_answer_request_pins_both_outcome_forms() {
    let answered = Request::Structured(StructuredRequest::QuestionAnswer {
        harness_id: "h".into(),
        question_id: "q_0123456789abcdef0123456789abcdef".into(),
        outcome: QuestionAnswer::Answered {
            answers: vec![
                QuestionReply {
                    selected: vec!["A".into(), "B".into()],
                    text: None,
                },
                QuestionReply {
                    selected: Vec::new(),
                    text: Some("neither".into()),
                },
            ],
        },
    });
    assert_eq!(
        round_trip(&answered),
        json!({"group": "structured", "request": {
            "type": "questionAnswer", "harnessId": "h",
            "questionId": "q_0123456789abcdef0123456789abcdef",
            "outcome": {"outcome": "answered", "answers": [
                {"selected": ["A", "B"]},
                {"selected": [], "text": "neither"}]}}})
    );
    assert_eq!(answered.name(), "structured.questionAnswer");

    let declined = Request::Structured(StructuredRequest::QuestionAnswer {
        harness_id: "h".into(),
        question_id: "q_7".into(),
        outcome: QuestionAnswer::Declined,
    });
    assert_eq!(
        round_trip(&declined),
        json!({"group": "structured", "request": {
            "type": "questionAnswer", "harnessId": "h", "questionId": "q_7",
            "outcome": {"outcome": "declined"}}})
    );
}

#[test]
fn a_question_reply_may_omit_its_selection() {
    let reply: QuestionReply = serde_json::from_value(json!({"text": "t"})).unwrap();
    assert_eq!(reply.selected, Vec::<String>::new());
    assert_eq!(reply.text.as_deref(), Some("t"));
}

#[test]
fn a_pending_question_with_every_field_pins_its_wire_form() {
    let question = PendingQuestion {
        id: "q_0123456789abcdef0123456789abcdef".into(),
        harness_id: "h".into(),
        room_id: "r".into(),
        tool_call_id: "tc".into(),
        agent_id: Some("abc".into()),
        agent_type: Some("explore".into()),
        opened_at_ms: 1_700_000_000_000,
        questions: vec![QuestionItem {
            header: Some("Store".into()),
            question: "Where?".into(),
            multi_select: true,
            options: vec![QuestionOption {
                label: "Own".into(),
                description: Some("A new store".into()),
                preview: Some("mod questions;".into()),
            }],
        }],
    };
    let v = serde_json::to_value(&question).unwrap();
    assert_eq!(
        v,
        json!({
            "id": "q_0123456789abcdef0123456789abcdef",
            "harnessId": "h", "roomId": "r", "toolCallId": "tc", "agentId": "abc", "agentType": "explore",
            "openedAtMs": 1_700_000_000_000_i64,
            "questions": [{"header": "Store", "question": "Where?", "multiSelect": true,
                "options": [{"label": "Own", "description": "A new store",
                             "preview": "mod questions;"}]}]
        })
    );
    assert_eq!(
        serde_json::from_value::<PendingQuestion>(v).unwrap(),
        question
    );
}

#[test]
fn a_pending_question_omits_its_absent_optional_fields() {
    let question = PendingQuestion {
        id: "q_1".into(),
        harness_id: "h".into(),
        room_id: "r".into(),
        tool_call_id: "tc".into(),
        agent_id: None,
        agent_type: None,
        opened_at_ms: 5,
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
    };
    let v = serde_json::to_value(&question).unwrap();
    assert_eq!(
        v,
        json!({"id": "q_1", "harnessId": "h", "roomId": "r", "toolCallId": "tc", "openedAtMs": 5,
            "questions": [{"question": "Which?", "multiSelect": false,
                           "options": [{"label": "A"}]}]})
    );
    assert_eq!(
        serde_json::from_value::<PendingQuestion>(v).unwrap(),
        question
    );
}
