//! `send_message`'s routing (#1111) on a daemon with no links: what is
//! refused, and that a local send is what it always was. Sends over a link
//! are in `transport/net/tests/peer_mail_send.rs`.

use serde_json::{Value, json};

use super::auth::Caller;
use super::http::mail_context;
use super::mcp::call_tool;
use super::state::AgentApiState;
use super::tests::{fixture, harness, room, save};
use super::verbs::{MailContext, VerbError};
use crate::daemon::Daemon;
use crate::db::NewOutboxMessage;
use crate::dispatch::test_support::test_daemon;

const NOBODY: &str = "99999999-9999-4999-8999-999999999999";

fn daemon() -> (tempfile::TempDir, Daemon) {
    let dir = tempfile::tempdir().unwrap();
    let daemon = test_daemon(dir.path());
    let claude = |id| harness(id, "claude", "main");
    save(
        &daemon.db,
        &[
            room("s1", vec![claude("h1")]),
            room("s2", vec![claude("h2")]),
        ],
    );
    (dir, daemon)
}

fn api(daemon: &Daemon) -> &AgentApiState {
    daemon.agent_api.as_deref().expect("the agent API")
}

fn caller() -> Caller {
    Caller {
        room_id: "s1".into(),
        harness_id: Some("h1".into()),
        cwd: None,
        harness_label: None,
    }
}

async fn send(daemon: &Daemon, to: &str, body: &str) -> Result<Value, VerbError> {
    let api = api(daemon);
    let args = json!({ "to": to, "body": body });
    call_tool(api, &caller(), "send_message", &args, &mail_context(api)).await
}

fn nothing_queued(daemon: &Daemon) {
    assert_eq!(daemon.db.outbox_messages_sent_since("s1", 0).unwrap(), 0);
    assert_eq!(daemon.db.harness_messages_sent_since("s1", 0).unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unlinked_daemon_and_a_malformed_to_send_nothing() {
    let (_dir, daemon) = daemon();
    let err = send(&daemon, &format!("{NOBODY}/s2"), "hi")
        .await
        .unwrap_err();
    assert_eq!(
        err.message(),
        format!("unknown_daemon: no link to daemon {NOBODY}; nothing was sent or queued")
    );
    for to in [
        "nobody/s2".to_owned(),
        "/s2".to_owned(),
        format!("{NOBODY}/"),
        format!("{NOBODY}/x2"),
        format!("{NOBODY}/s2/h2"),
    ] {
        let err = send(&daemon, &to, "hi").await.unwrap_err();
        assert!(err.message().starts_with("invalid_id: "), "{to}: {err:?}");
    }
    // The body is checked before the address is.
    let err = send(&daemon, &format!("{NOBODY}/s2"), "")
        .await
        .unwrap_err();
    assert_eq!(err.message(), "a message needs a body");
    nothing_queued(&daemon);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bare_or_own_qualified_id_is_the_local_send_with_its_reply_unchanged() {
    let (_dir, daemon) = daemon();
    let own = &daemon.identity.daemon_id;
    for to in ["s2".to_owned(), format!("{own}/s2"), format!("{own}/h2")] {
        let out = send(&daemon, &to, "hi").await.unwrap();
        let mut keys: Vec<&str> = out
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "messageId",
                "toHarnessId",
                "toHarnessName",
                "toRoomId",
                "toRoomName"
            ],
            "{to}"
        );
        assert_eq!(
            (&out["toRoomId"], &out["toHarnessId"]),
            (&json!("s2"), &json!("h2"))
        );
    }
    assert_eq!(daemon.db.all_harness_messages("s2", "h2").unwrap().len(), 3);
    assert_eq!(daemon.db.outbox_messages_sent_since("s1", 0).unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn queued_mail_counts_against_a_local_sends_rate_cap() {
    let (_dir, daemon) = daemon();
    let now = crate::review::now_ms();
    for i in 0..29 {
        let queued = NewOutboxMessage {
            id: format!("m{i}"),
            to_daemon_id: NOBODY.to_owned(),
            from_room_id: "s1".to_owned(),
            created_ms: now,
            expires_ms: i64::MAX,
            ..Default::default()
        };
        daemon.db.insert_outbox_message(&queued).unwrap();
    }
    send(&daemon, "s2", "the thirtieth").await.unwrap();
    let err = send(&daemon, "s2", "one more").await.unwrap_err();
    assert!(
        err.message()
            .starts_with("rate limit: this room has sent 30 messages"),
        "{err:?}"
    );
}

#[tokio::test]
async fn without_the_mail_wiring_a_foreign_send_is_refused() {
    let f = fixture();
    save(&f.db, &[room("s1", vec![harness("h1", "claude", "main")])]);
    let state = AgentApiState::for_test(f.db.clone());
    let args = json!({ "to": format!("{NOBODY}/s2"), "body": "hi" });
    let err = call_tool(
        &state,
        &caller(),
        "send_message",
        &args,
        &MailContext::permissive(),
    )
    .await
    .unwrap_err();
    assert_eq!(
        err.message(),
        "mail to linked machines is not available here; nothing was sent or queued"
    );
    assert_eq!(f.db.outbox_messages_sent_since("s1", 0).unwrap(), 0);
}
