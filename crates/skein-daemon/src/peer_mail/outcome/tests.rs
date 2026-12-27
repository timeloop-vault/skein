use std::time::Duration;

use serde_json::{Value, json};

use super::*;

fn reply(value: Value) -> Reply {
    Reply::Json(value)
}

fn not_now(reason: &str) -> Attempt {
    Attempt::NotNow(reason.to_owned())
}

fn refusal(text: &str) -> Attempt {
    Attempt::from_reply(Err(text.to_owned()))
}

#[test]
fn every_final_code_is_a_refusal() {
    for code in [
        "not_found",
        "archived",
        "cannot_read_mail",
        "mail_disabled",
        "duplicate_id",
        "invalid_id",
        "invalid_body",
        "peer_scope",
    ] {
        assert_eq!(refusal(code), Attempt::Refused(code));
    }
}

#[test]
fn any_other_refusal_is_retried() {
    for code in [
        "inbox_full",
        "rate_limited",
        "not_implemented",
        "daemon_incompatible",
        "something_new",
        "Not_Found",
    ] {
        assert_eq!(refusal(code), not_now(code));
    }
    assert_eq!(refusal("not_found\n"), not_now("not_found"));
}

#[test]
fn a_hostile_reason_is_one_capped_line() {
    assert_eq!(
        refusal("no\r\nway\u{202e}\u{1b}[31m\u{2066}"),
        not_now("no  way[31m")
    );
    assert_eq!(refusal(&"x".repeat(1000)), not_now(&"x".repeat(200)));
    assert_eq!(refusal(" \n\u{202e}"), not_now("refused"));
}

#[test]
fn a_good_reply_is_delivered_with_cleaned_names() {
    let got = Attempt::from_reply(Ok(reply(json!({
        "roomId": "sab12c",
        "roomName": format!("a\nb\u{202e}{}", "c".repeat(100)),
        "harnessId": "h1",
        "harnessName": "\u{202e}",
    }))));
    assert_eq!(
        got,
        Attempt::Delivered(PeerMailDelivered {
            room_id: "sab12c".to_owned(),
            room_name: Some(format!("a b{}", "c".repeat(61))),
            harness_id: "h1".to_owned(),
            harness_name: None,
        })
    );
}

#[test]
fn a_bad_reply_is_no_answer() {
    let bad = [
        reply(json!("pong")),
        reply(json!({})),
        reply(json!({ "roomId": "room", "harnessId": "h1" })),
        reply(json!({ "roomId": "s1", "harnessId": "s1" })),
        Reply::Bytes(vec![1]),
    ];
    for response in bad {
        assert_eq!(
            Attempt::from_reply(Ok(response)),
            Attempt::NoAnswer("bad_reply")
        );
    }
}

#[test]
fn only_a_request_that_was_not_sent_is_not_now() {
    for (error, reason) in [
        (PeerCallError::Offline, "daemon_offline"),
        (PeerCallError::Incompatible, "daemon_incompatible"),
        (PeerCallError::UnknownDaemon, "unknown_daemon"),
    ] {
        assert_eq!(Attempt::from_link_error(error), not_now(reason));
    }
    let unknown = Attempt::NoAnswer("outcome_unknown");
    assert_eq!(
        Attempt::from_link_error(PeerCallError::OutcomeUnknown),
        unknown
    );

    assert_eq!(Attempt::from_call(None), not_now("daemon_offline"));
    for error in [
        CallError::Disconnected,
        CallError::TimedOut(Duration::from_secs(1)),
        CallError::Send("closing".to_owned()),
    ] {
        assert_eq!(Attempt::from_call(Some(Err(error))), unknown);
    }
    assert_eq!(
        Attempt::from_call(Some(Ok(Err("archived".to_owned())))),
        Attempt::Refused("archived")
    );
}
