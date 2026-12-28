//! Connection tests against a fake agent.

use std::io::{ErrorKind, PipeWriter, Write, pipe};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::support::{Event, Fake, Recorder, WAIT};
use super::{
    AcpError, CloseReason, Connection, ElicitationOutcome, ElicitationRequest, PermissionOutcome,
    update_parent_tool_use_id,
};

fn perm_params(tool_call_id: &str) -> Value {
    json!({
        "sessionId": "s1",
        "toolCall": {
            "toolCallId": tool_call_id, "title": "Run ls", "kind": "execute", "content": [],
            "_meta": {"claudeCode": {"toolName": "Bash", "parentToolUseId": "toolu_parent"}}
        },
        "options": [
            {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
            {"optionId": "reject", "name": "Reject", "kind": "reject_once"}
        ]
    })
}

#[allow(clippy::needless_pass_by_value)]
fn agent_request(id: Value, method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

#[test]
fn responses_route_to_their_callers_out_of_order() {
    let mut fake = Fake::new();
    let (c1, c2) = (fake.conn.clone(), fake.conn.clone());
    let t1 = thread::spawn(move || c1.request("a", json!({}), WAIT));
    let first = fake.read();
    let t2 = thread::spawn(move || c2.request("b", json!({}), WAIT));
    let second = fake.read();
    // Answer the later request first.
    fake.send(&json!({"jsonrpc": "2.0", "id": second["id"], "result": {"n": 2}}));
    fake.send(&json!({"jsonrpc": "2.0", "id": first["id"], "result": {"n": 1}}));
    assert_eq!(t1.join().unwrap().unwrap(), json!({"n": 1}));
    assert_eq!(t2.join().unwrap().unwrap(), json!({"n": 2}));
    assert_eq!(first["method"], "a");
    assert_eq!(first["jsonrpc"], "2.0");
}

#[test]
fn rpc_error_reply_is_an_error() {
    let mut fake = Fake::new();
    let c = fake.conn.clone();
    let t = thread::spawn(move || c.request("x", json!({}), WAIT));
    let req = fake.read();
    fake.send(
        &json!({"jsonrpc": "2.0", "id": req["id"], "error": {"code": -32000, "message": "nope"}}),
    );
    assert_eq!(
        t.join().unwrap(),
        Err(AcpError::Rpc {
            code: -32000,
            message: "nope".into()
        })
    );
}

#[test]
fn prompt_finishes_after_other_traffic_and_does_not_block() {
    let mut fake = Fake::new();
    let id = fake.conn.send_prompt("s1", "hello").unwrap();
    let sent = fake.read();
    assert_eq!(sent["method"], "session/prompt");
    assert_eq!(sent["id"], id);
    assert_eq!(
        sent["params"],
        json!({"sessionId": "s1", "prompt": [{"type": "text", "text": "hello"}]})
    );
    fake.send(&json!({"jsonrpc": "2.0", "method": "session/update",
        "params": {"sessionId": "s1", "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "hi"}}}}));
    assert!(matches!(fake.event(), Event::Update { tag, .. } if tag == "agent_message_chunk"));
    fake.send(&json!({"jsonrpc": "2.0", "id": id, "result": {"stopReason": "end_turn"}}));
    assert_eq!(fake.event(), Event::Prompt(id, Ok("end_turn".into())));
}

#[test]
fn two_queued_prompts_finish_in_order() {
    let mut fake = Fake::new();
    let a = fake.conn.send_prompt("s1", "one").unwrap();
    let b = fake.conn.send_prompt("s1", "two").unwrap();
    assert!(b > a);
    fake.read();
    fake.read();
    fake.send(&json!({"jsonrpc": "2.0", "id": a, "result": {"stopReason": "end_turn"}}));
    fake.send(&json!({"jsonrpc": "2.0", "id": b, "result": {"stopReason": "cancelled"}}));
    assert_eq!(fake.event(), Event::Prompt(a, Ok("end_turn".into())));
    assert_eq!(fake.event(), Event::Prompt(b, Ok("cancelled".into())));
}

#[test]
fn prompt_error_and_missing_stop_reason() {
    let mut fake = Fake::new();
    let a = fake.conn.send_prompt("s1", "x").unwrap();
    let b = fake.conn.send_prompt("s1", "y").unwrap();
    fake.read();
    fake.read();
    fake.send(&json!({"jsonrpc": "2.0", "id": a, "error": {"code": -1, "message": "boom"}}));
    fake.send(&json!({"jsonrpc": "2.0", "id": b, "result": {}}));
    assert_eq!(
        fake.event(),
        Event::Prompt(
            a,
            Err(AcpError::Rpc {
                code: -1,
                message: "boom".into()
            })
        )
    );
    assert!(matches!(fake.event(), Event::Prompt(id, Err(AcpError::Protocol(_))) if id == b));
}

#[test]
fn cancel_is_a_notification() {
    let mut fake = Fake::new();
    fake.conn.cancel("s1").unwrap();
    let msg = fake.read();
    assert_eq!(msg["method"], "session/cancel");
    assert_eq!(msg["params"], json!({"sessionId": "s1"}));
    assert!(msg.get("id").is_none());
}

#[test]
fn unknown_update_tag_reaches_the_handler_raw() {
    let mut fake = Fake::new();
    let update = json!({"sessionUpdate": "brand_new_thing", "x": [1, 2], "_meta": {"claudeCode": {"parentToolUseId": "toolu_9"}}});
    fake.send(&json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}}));
    let Event::Update {
        session_id,
        tag,
        update: got,
    } = fake.event()
    else {
        panic!("expected an update");
    };
    assert_eq!(
        (session_id.as_str(), tag.as_str()),
        ("s1", "brand_new_thing")
    );
    assert_eq!(got, update);
    assert_eq!(update_parent_tool_use_id(&got), Some("toolu_9"));
}

#[test]
fn permission_is_held_then_answered_selected_with_string_id_echoed() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!("req-7"),
        "session/request_permission",
        perm_params("tc1"),
    ));
    let Event::Permission(id, req) = fake.event() else {
        panic!("expected a permission request");
    };
    assert_eq!(id, json!("req-7"));
    assert_eq!(req.session_id, "s1");
    assert_eq!(req.tool_call.tool_call_id, "tc1");
    assert_eq!(req.options.len(), 2);
    assert_eq!(req.parent_tool_use_id(), Some("toolu_parent"));
    assert_eq!(req.tool_name(), Some("Bash"));
    // Other traffic flows while the request is held.
    let prompt = fake.conn.send_prompt("s1", "x").unwrap();
    assert_eq!(fake.read()["id"], prompt);
    fake.conn
        .answer_permission(&id, &PermissionOutcome::Selected("allow".into()))
        .unwrap();
    assert_eq!(
        fake.read(),
        json!({"jsonrpc": "2.0", "id": "req-7", "result": {"outcome": {"outcome": "selected", "optionId": "allow"}}})
    );
    // Answered once only.
    assert!(matches!(
        fake.conn
            .answer_permission(&id, &PermissionOutcome::Cancelled),
        Err(AcpError::NotPending)
    ));
}

#[test]
fn permission_answered_cancelled_with_numeric_id() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!(41),
        "session/request_permission",
        perm_params("tc2"),
    ));
    let Event::Permission(id, _) = fake.event() else {
        panic!()
    };
    fake.conn
        .answer_permission(&id, &PermissionOutcome::Cancelled)
        .unwrap();
    assert_eq!(
        fake.read(),
        json!({"jsonrpc": "2.0", "id": 41, "result": {"outcome": {"outcome": "cancelled"}}})
    );
}

#[test]
fn a_permission_the_handler_refuses_is_answered_cancelled_at_once() {
    let mut fake = Fake::refusing_requests();
    fake.send(&agent_request(
        json!("req-9"),
        "session/request_permission",
        perm_params("tc5"),
    ));
    let Event::Permission(id, _) = fake.event() else {
        panic!("expected a permission request");
    };
    assert_eq!(
        fake.read(),
        json!({"jsonrpc": "2.0", "id": "req-9", "result": {"outcome": {"outcome": "cancelled"}}})
    );
    assert!(matches!(
        fake.conn
            .answer_permission(&id, &PermissionOutcome::Selected("allow".into())),
        Err(AcpError::NotPending)
    ));
}

#[test]
fn a_permission_the_handler_takes_gets_no_automatic_reply() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!(8),
        "session/request_permission",
        perm_params("tc6"),
    ));
    assert!(matches!(fake.event(), Event::Permission(..)));
    // Answered by the reader thread after the permission was routed, so an
    // automatic reply would have to come before it.
    fake.send(&agent_request(json!("after"), "terminal/create", json!({})));
    assert_eq!(fake.read()["id"], "after");
}

#[test]
fn cancel_request_notification_cancels_a_pending_permission() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!(5),
        "session/request_permission",
        perm_params("tc3"),
    ));
    let Event::Permission(id, _) = fake.event() else {
        panic!()
    };
    fake.send(&json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": 5}}));
    assert_eq!(fake.event(), Event::PermissionCancelled(json!(5)));
    assert!(
        fake.conn
            .answer_permission(&id, &PermissionOutcome::Cancelled)
            .is_err()
    );
    // `id` spelling, and a cancel for something not pending, are both quiet.
    fake.send(&agent_request(
        json!(6),
        "session/request_permission",
        perm_params("tc4"),
    ));
    assert!(matches!(fake.event(), Event::Permission(..)));
    fake.send(&json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"id": 99}}));
    fake.send(&json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"id": 6}}));
    assert_eq!(fake.event(), Event::PermissionCancelled(json!(6)));
}

#[test]
fn unknown_agent_request_gets_method_not_found() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!("fs-1"),
        "fs/read_text_file",
        json!({"path": "x"}),
    ));
    assert_eq!(
        fake.read(),
        json!({"jsonrpc": "2.0", "id": "fs-1", "error": {"code": -32601, "message": "method not found"}})
    );
    fake.send(&agent_request(json!(2), "terminal/create", json!({})));
    assert_eq!(fake.read()["error"]["code"], -32601);
}

#[test]
fn malformed_permission_params_get_invalid_params() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!(3),
        "session/request_permission",
        json!("nonsense"),
    ));
    assert_eq!(fake.read()["error"]["code"], -32602);
}

fn form_params() -> Value {
    json!({
        "mode": "form", "sessionId": "s1", "toolCallId": "toolu_q", "message": "Which DB?",
        "requestedSchema": {"type": "object", "properties": {"q0": {"type": "string"}}}
    })
}

fn elicitation(fake: &Fake) -> ElicitationRequest {
    let Event::Elicitation(req) = fake.event() else {
        panic!("expected an elicitation");
    };
    req
}

#[test]
fn a_form_reaches_the_handler_with_its_fields() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!("q-1"),
        "elicitation/create",
        form_params(),
    ));
    assert_eq!(
        elicitation(&fake),
        ElicitationRequest {
            id: json!("q-1"),
            session_id: "s1".into(),
            tool_call_id: Some("toolu_q".into()),
            message: "Which DB?".into(),
            mode: "form".into(),
            requested_schema: form_params()["requestedSchema"].clone(),
        }
    );
    // Nothing is missing that the client requires: every field has a default.
    fake.send(&agent_request(json!(2), "elicitation/create", json!({})));
    assert_eq!(
        elicitation(&fake),
        ElicitationRequest {
            id: json!(2),
            session_id: String::new(),
            tool_call_id: None,
            message: String::new(),
            mode: "form".into(),
            requested_schema: Value::Null,
        }
    );
}

#[test]
fn a_form_the_handler_refuses_is_answered_cancel_at_once() {
    let mut fake = Fake::refusing_requests();
    fake.send(&agent_request(
        json!("q-2"),
        "elicitation/create",
        form_params(),
    ));
    let req = elicitation(&fake);
    assert_eq!(
        fake.read(),
        json!({"jsonrpc": "2.0", "id": "q-2", "result": {"action": "cancel"}})
    );
    assert_eq!(
        fake.conn
            .answer_elicitation(&req.id, &ElicitationOutcome::Decline),
        Err(AcpError::NotPending)
    );
}

#[test]
fn a_form_is_answered_once_with_each_outcome() {
    let mut fake = Fake::new();
    let content = json!({"q0": "postgres"});
    let cases = [
        (
            ElicitationOutcome::Accept {
                content: content.clone(),
            },
            json!({"action": "accept", "content": content}),
        ),
        (ElicitationOutcome::Decline, json!({"action": "decline"})),
        (ElicitationOutcome::Cancel, json!({"action": "cancel"})),
    ];
    for (n, (outcome, result)) in cases.into_iter().enumerate() {
        fake.send(&agent_request(
            json!(n),
            "elicitation/create",
            form_params(),
        ));
        let id = elicitation(&fake).id;
        // A form is not a permission request.
        assert_eq!(
            fake.conn
                .answer_permission(&id, &PermissionOutcome::Cancelled),
            Err(AcpError::NotPending)
        );
        fake.conn.answer_elicitation(&id, &outcome).unwrap();
        assert_eq!(
            fake.read(),
            json!({"jsonrpc": "2.0", "id": n, "result": result})
        );
        assert_eq!(
            fake.conn.answer_elicitation(&id, &outcome),
            Err(AcpError::NotPending)
        );
    }
}

#[test]
fn cancel_request_notification_cancels_a_pending_form() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!(5),
        "elicitation/create",
        form_params(),
    ));
    let id = elicitation(&fake).id;
    fake.send(&json!({"jsonrpc": "2.0", "method": "$/cancel_request", "params": {"requestId": 5}}));
    assert_eq!(fake.event(), Event::ElicitationCancelled(json!(5)));
    assert_eq!(
        fake.conn
            .answer_elicitation(&id, &ElicitationOutcome::Cancel),
        Err(AcpError::NotPending)
    );
}

#[test]
fn malformed_elicitation_params_get_invalid_params() {
    let mut fake = Fake::new();
    fake.send(&agent_request(
        json!(3),
        "elicitation/create",
        json!("nonsense"),
    ));
    assert_eq!(fake.read()["error"]["code"], -32602);
}

#[test]
fn eof_fails_blocked_request_finishes_prompts_and_closes_once() {
    let mut fake = Fake::new();
    let c = fake.conn.clone();
    let t = thread::spawn(move || c.request("slow", json!({}), WAIT));
    fake.read();
    let a = fake.conn.send_prompt("s1", "a").unwrap();
    let b = fake.conn.send_prompt("s1", "b").unwrap();
    fake.read();
    fake.read();
    fake.hang_up();
    assert_eq!(t.join().unwrap(), Err(AcpError::Closed));
    assert_eq!(fake.event(), Event::Prompt(a, Err(AcpError::Closed)));
    assert_eq!(fake.event(), Event::Prompt(b, Err(AcpError::Closed)));
    assert_eq!(fake.event(), Event::Closed(CloseReason::Eof));
    assert!(
        fake.events
            .recv_timeout(Duration::from_millis(200))
            .is_err(),
        "closed is called once"
    );
    assert!(fake.conn.is_closed());
    assert_eq!(
        fake.conn.request("x", json!({}), WAIT),
        Err(AcpError::Closed)
    );
    assert_eq!(fake.conn.send_prompt("s1", "x"), Err(AcpError::Closed));
}

/// A writer whose agent exits during the write: it closes the agent's output,
/// waits until the reader has reported the prompt, then fails.
struct DiesOnWrite {
    agent_out: Option<PipeWriter>,
    events: Receiver<Event>,
    reported: Sender<Event>,
}

impl Write for DiesOnWrite {
    fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
        self.agent_out = None;
        let event = self.events.recv_timeout(WAIT).expect("a report");
        let _ = self.reported.send(event);
        Err(ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_failed_prompt_write_the_reader_already_reported_is_not_an_error_too() {
    let (client_in, agent_out) = pipe().expect("pipe");
    let (handler, events) = Recorder::channel();
    let (reported, report) = mpsc::channel();
    let writer = DiesOnWrite {
        agent_out: Some(agent_out),
        events,
        reported,
    };
    let conn = Connection::start(client_in, writer, handler);

    let id = conn.send_prompt("s1", "a").expect("reported by the reader");
    assert_eq!(
        report.try_recv(),
        Ok(Event::Prompt(id, Err(AcpError::Closed)))
    );
}

#[test]
fn request_times_out_and_a_late_reply_is_ignored() {
    let mut fake = Fake::new();
    let r = fake
        .conn
        .request("slow", json!({}), Duration::from_millis(50));
    assert_eq!(r, Err(AcpError::Timeout));
    let req = fake.read();
    fake.send(&json!({"jsonrpc": "2.0", "id": req["id"], "result": {}}));
    fake.send(&json!({"jsonrpc": "2.0", "id": 9999, "result": {}}));
    // Still healthy afterwards.
    let a = fake.conn.send_prompt("s1", "a").unwrap();
    fake.read();
    fake.send(&json!({"jsonrpc": "2.0", "id": a, "result": {"stopReason": "end_turn"}}));
    assert_eq!(fake.event(), Event::Prompt(a, Ok("end_turn".into())));
}

#[test]
fn garbage_lines_are_skipped() {
    let mut fake = Fake::new();
    fake.send_raw(b"this is not json\n");
    fake.send_raw(b"[1,2,3]\n");
    fake.send_raw(b"{\"no\":\"rpc\"}\n");
    fake.send_raw(b"\n");
    fake.send_raw(b"{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":{\"sessionId\":\"s\",\"update\":{\"sessionUpdate\":\"plan\"}}}\r\n");
    assert!(matches!(fake.event(), Event::Update { tag, .. } if tag == "plan"));
    assert!(!fake.conn.is_closed());
}

#[test]
fn oversize_line_closes_the_connection() {
    let mut fake = Fake::with_limit(Some(64));
    fake.send_raw(&[b'a'; 200]);
    fake.send_raw(b"\n");
    let Event::Closed(CloseReason::Error(msg)) = fake.event() else {
        panic!("expected a close with an error");
    };
    assert!(msg.contains("64"));
    assert!(fake.conn.is_closed());
}

#[test]
fn a_line_exactly_at_the_limit_is_accepted() {
    let mut fake = Fake::with_limit(Some(200));
    let msg = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"plan"}}}"#;
    assert!(msg.len() <= 200);
    fake.send_raw(msg.as_bytes());
    fake.send_raw(b"\n");
    assert!(matches!(fake.event(), Event::Update { .. }));
}
