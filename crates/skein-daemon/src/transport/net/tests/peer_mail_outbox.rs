//! What becomes of mail that has to wait (#1112), over two whole daemons:
//! refusal, expiry and the caps on both ends.

use std::sync::Arc;

use serde_json::{Value, json};

use super::peer_mail_ending::{notices, queue};
use super::peer_mail_send::{caller, send, sender};
use super::peer_mail_support::{Pair, Way};
use super::support_http::eventually;
use crate::agent_api::mcp::call_tool;
use crate::agent_api::state::AgentApiState;
use crate::agent_api::tests::{harness, room, save};
use crate::agent_api::verbs::MailContext;
use crate::db::test_support::{age_peer_messages, set_outbox_expiry};
use crate::db::{HarnessMessageRow, NewOutboxMessage, OutboxState};

async fn tool(state: &AgentApiState, name: &str, args: Value) -> Value {
    let mail = MailContext::permissive();
    call_tool(state, &caller(), name, &args, &mail)
        .await
        .unwrap()
}

/// The entry of message `id` in the sender's history.
async fn history(state: &AgentApiState, id: &str) -> Value {
    let out = tool(state, "message_history", json!({ "direction": "out" })).await;
    let messages = out["messages"].as_array().unwrap();
    messages.iter().find(|m| m["id"] == id).unwrap().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_queued_message_refused_for_good_is_told_once() {
    let pair = Pair::linked(None).await;
    pair.pause().await;
    let (state, _) = sender(&pair.a);
    let to = format!("{}/s2", pair.b.id);
    let out = send(&state, &to, "are you there").await.unwrap();
    let id = out["messageId"].as_str().unwrap().to_owned();
    let mut archived = room("s2", vec![harness("h2", "claude", "main")]);
    archived.archived = Some(1);
    save(&pair.b.daemon.db, &[archived]);
    pair.resume().await;
    eventually("the notice", || !notices(&pair.a, "s1", "h1").is_empty()).await;

    let read = tool(&state, "read_messages", json!({})).await;
    let messages = read["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["notice"], "undeliverable");
    assert_eq!(messages[0]["aboutMessageId"], json!(id));
    let entry = history(&state, &id).await;
    assert_eq!(entry["delivery"], "failed");
    assert_eq!(entry["reason"], "archived");
    let stored = pair.b.daemon.db.all_harness_messages("s2", "h2").unwrap();
    assert_eq!(stored, []);
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_that_expires_offline_is_never_delivered() {
    let mut pair = Pair::linked(None).await;
    pair.pause().await;
    let id = queue(&pair, Way::AToB, "too late").await;
    set_outbox_expiry(&pair.a.db, &id, 1);
    pair.restart_sender(Way::AToB).await;
    eventually("the notice", || !notices(&pair.a, "s1", "h1").is_empty()).await;
    assert_eq!(pair.outbox(Way::AToB, &id).state, OutboxState::Expired);
    let (state, _) = sender(&pair.a);
    assert_eq!(history(&state, &id).await["delivery"], "expired");

    pair.resume().await;
    let next = queue_or_deliver(&pair, "on time").await;
    pair.delivered(Way::AToB, &next).await;
    let bodies: Vec<_> = pair.inbox(Way::AToB).into_iter().map(|m| m.body).collect();
    assert_eq!(bodies, ["on time"]);
    assert_eq!(notices(&pair.a, "s1", "h1").len(), 1);
}

/// The id of a send on a live link, however far it got.
async fn queue_or_deliver(pair: &Pair, body: &str) -> String {
    match pair.send(Way::AToB, body).await {
        crate::peer_mail::SendOutcome::Delivered { message_id, .. }
        | crate::peer_mail::SendOutcome::Queued { message_id } => message_id,
        refused @ crate::peer_mail::SendOutcome::Refused { .. } => panic!("{refused:?}"),
    }
}

/// Puts `count` queued rows of `room` in the outbox, old enough to be outside
/// the send rate.
fn fill_outbox(pair: &Pair, room: &str, count: usize) {
    let now = crate::review::now_ms();
    for n in 0..count {
        pair.a
            .db
            .insert_outbox_message(&NewOutboxMessage {
                id: format!("{room}-{n}"),
                to_daemon_id: pair.b.id.clone(),
                to_id: "s2".to_owned(),
                from_room_id: room.to_owned(),
                body: "waiting".to_owned(),
                created_ms: now - 120_000,
                expires_ms: now + 3_600_000,
                ..Default::default()
            })
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_queue_refuses_the_send() {
    let pair = Pair::linked(None).await;
    pair.pause().await;
    let (state, _) = sender(&pair.a);
    let to = format!("{}/s2", pair.b.id);

    fill_outbox(&pair, "s1", 100);
    let err = send(&state, &to, "one more").await.unwrap_err();
    let expected = "outbox_full: the queue of this room is full (100 ";
    assert!(err.message().starts_with(expected), "{}", err.message());

    fill_outbox(&pair, "elsewhere", 400);
    let err = send(&state, &to, "one more").await.unwrap_err();
    let expected = format!(
        "outbox_full: the queue for daemon {} is full (500 ",
        pair.b.id
    );
    assert!(err.message().starts_with(&expected), "{}", err.message());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_sends_store_no_more_than_the_rate() {
    let pair = Pair::linked(None).await;
    pair.pause().await;
    let (state, _) = sender(&pair.a);
    let foreign = format!("{}/s2", pair.b.id);
    let tasks: Vec<_> = (0..60)
        .map(|n| {
            let state = Arc::clone(&state);
            let to = if n % 2 == 0 {
                "s2".to_owned()
            } else {
                foreign.clone()
            };
            tokio::spawn(async move { send(&state, &to, "burst").await })
        })
        .collect();
    let mut sent = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(_) => sent += 1,
            Err(e) => assert!(
                e.message().contains("in the last minute"),
                "{}",
                e.message()
            ),
        }
    }
    assert_eq!(sent, 30);
    let local = pair.a.db.harness_messages_sent_since("s1", 0).unwrap();
    let queued = pair.a.db.outbox_messages_sent_since("s1", 0).unwrap();
    assert_eq!(local + queued, 30, "{local} local, {queued} linked");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_receiver_over_its_cap_leaves_the_message_queued_until_it_allows() {
    let pair = Pair::linked(None).await;
    let a_id = pair.a.identity.daemon_id.clone();
    let now = crate::review::now_ms();
    for n in 0..120 {
        pair.b
            .daemon
            .db
            .insert_harness_message(&HarnessMessageRow {
                id: format!("earlier-{n}"),
                room_id: "s2".to_owned(),
                harness_id: "h2".to_owned(),
                from_room_id: "s1".to_owned(),
                body: "earlier".to_owned(),
                // Ahead, so a slow run stays inside the window.
                created_ms: now + 3_600_000,
                read_ms: Some(now),
                from_daemon_id: Some(a_id.clone()),
                ..Default::default()
            })
            .unwrap();
    }
    let id = queue(&pair, Way::AToB, "wait your turn").await;
    let row = pair.outbox(Way::AToB, &id);
    assert_eq!(row.state, OutboxState::Queued);
    assert_eq!(row.last_error.as_deref(), Some("rate_limited"));
    assert_eq!(pair.inbox(Way::AToB), []);

    age_peer_messages(&pair.b.daemon.db, &a_id);
    pair.delivered(Way::AToB, &id).await;
    assert_eq!(pair.inbox(Way::AToB).len(), 1);
    assert_eq!(notices(&pair.a, "s1", "h1"), []);
}
