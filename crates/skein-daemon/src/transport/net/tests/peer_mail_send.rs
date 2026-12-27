//! `send_message` to a linked daemon (#1111), through `call_tool` and the
//! HTTP route, over two whole daemons.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::peer_mail_support::{Fault, Pair, Way};
use super::support_http::eventually;
use crate::agent_api::auth::{self, Caller};
use crate::agent_api::daemon_handles::{DaemonHandles, PeerMail};
use crate::agent_api::groups::ToolGroups;
use crate::agent_api::mcp::call_tool;
use crate::agent_api::state::AgentApiState;
use crate::agent_api::tests::{harness, room, save};
use crate::agent_api::verbs::{MailContext, VerbError};
use crate::daemon::Daemon;
use crate::db::{HarnessMessageRow, action_kind};
use crate::peer_mail::PeerDirectory;

pub(super) type Notified = Arc<Mutex<Vec<(String, String)>>>;

/// An agent API over `daemon`'s own db, router and links, which records what
/// it tells the mail hook.
pub(super) fn sender(daemon: &Daemon) -> (Arc<AgentApiState>, Notified) {
    let mut state = AgentApiState::for_test(Arc::clone(&daemon.db));
    state.daemon_id.clone_from(&daemon.identity.daemon_id);
    let handles = DaemonHandles {
        rooms: Arc::clone(&daemon.rooms),
        runner: None,
        harness_config: None,
        verb_lock: tokio::sync::Mutex::new(()),
        peer_mail: Some(PeerMail {
            router: Arc::clone(&daemon.mail_router),
            directory: PeerDirectory::new(Arc::clone(&daemon.peer_links), daemon.devices.clone()),
        }),
        peer_rooms: None,
    };
    assert!(state.set_daemon_handles(handles).is_ok());
    let notified = Notified::default();
    let into = Arc::clone(&notified);
    state.set_mail_hook(Arc::new(move |room: &str, harness: &str| {
        into.lock().push((room.to_owned(), harness.to_owned()));
    }));
    (Arc::new(state), notified)
}

pub(super) fn caller() -> Caller {
    Caller {
        room_id: "s1".into(),
        harness_id: Some("h1".into()),
        cwd: None,
        harness_label: None,
    }
}

pub(super) async fn send(state: &AgentApiState, to: &str, body: &str) -> Result<Value, VerbError> {
    let args = json!({ "to": to, "body": body });
    let mail = MailContext::permissive();
    call_tool(state, &caller(), "send_message", &args, &mail).await
}

/// The payloads of the `kind` rows of room `room`.
fn actions(daemon: &Daemon, room: &str, harness: &str, kind: &str) -> Vec<Value> {
    daemon
        .db
        .recent_harness_actions_by_room(room, 0, 100)
        .unwrap()
        .into_iter()
        .filter(|a| a.harness_id == harness && a.kind == kind)
        .map(|a| serde_json::from_str(&a.payload).unwrap())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_delivered_send_names_the_recipient_and_records_one_message_out() {
    for (way, label) in [(Way::AToB, "side b"), (Way::BToA, "peer")] {
        let pair = Pair::linked(None).await;
        let (state, _) = sender(pair.sender(way));
        let there = pair.receiver(way).identity.daemon_id.clone();
        let q = |id: &str| format!("{there}/{id}");

        let out = send(&state, &q("s2"), "the body").await.unwrap();
        let id = out["messageId"].as_str().unwrap().to_owned();
        assert_eq!(
            out,
            json!({
                "messageId": id,
                "state": "delivered",
                "daemon": { "id": there, "hostName": label },
                "to": q("s2"),
                "toRoomId": q("s2"),
                "toHarnessId": q("h2"),
                "toRoomName": out["toRoomName"],
                "toHarnessName": "main",
            }),
            "{way:?}"
        );
        let room_name = out["toRoomName"].as_str().unwrap();

        let rows = actions(pair.sender(way), "s1", "h1", action_kind::MESSAGE_OUT);
        assert_eq!(
            rows,
            [json!({
                "message_id": id,
                "from_room_id": "s1",
                "from_room_name": rows[0]["from_room_name"],
                "from_harness_id": "h1",
                "from_harness_label": "claude · main",
                "to_room_id": q("s2"),
                "to_room_name": format!("{room_name} @ {label}"),
                "to_harness_id": q("h2"),
                "to_harness_label": "main",
            })],
            "{way:?}"
        );
        let fed_in = actions(pair.sender(way), "s2", "h2", action_kind::MESSAGE_IN);
        assert!(fed_in.is_empty(), "{way:?}");

        let stored = pair
            .receiver(way)
            .db
            .all_harness_messages("s2", "h2")
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(
            stored[0].from_harness_name.as_deref(),
            Some("claude · main")
        );
        // `s2` is a room here too: it got nothing.
        let here = pair
            .sender(way)
            .db
            .all_harness_messages("s2", "h2")
            .unwrap();
        assert!(here.is_empty(), "{way:?}");

        // And the bare id stays here.
        send(&state, "s2", "local").await.unwrap();
        let stored = pair
            .receiver(way)
            .db
            .all_harness_messages("s2", "h2")
            .unwrap();
        assert_eq!(stored.len(), 1, "{way:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unreachable_daemon_queues_the_send() {
    let pair = Pair::linked(None).await;
    pair.pause().await;
    let (state, _) = sender(&pair.a);
    let there = pair.b.id.clone();

    let out = send(&state, &format!("{there}/h2"), "later").await.unwrap();
    let id = out["messageId"].as_str().unwrap().to_owned();
    assert_eq!(
        out,
        json!({
            "messageId": id,
            "state": "queued",
            "daemon": { "id": there, "hostName": "side b" },
            "to": format!("{there}/h2"),
        })
    );
    let rows = actions(&pair.a, "s1", "h1", action_kind::MESSAGE_OUT);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["to_room_name"], "h2 @ side b");
    assert_eq!(rows[0]["to_room_id"], Value::Null);
    assert_eq!(rows[0]["to_harness_id"], Value::Null);
    assert!(!rows[0].to_string().contains("later"));

    pair.resume().await;
    pair.delivered(Way::AToB, &id).await;
}

fn refused(err: &VerbError, code: &str) {
    let message = err.message();
    assert!(message.starts_with(&format!("{code}: ")), "{message}");
    assert!(
        message.ends_with("it was not delivered and is not queued"),
        "{message}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_final_refusal_is_the_tools_error() {
    let pair = Pair::linked(None).await;
    let (state, _) = sender(&pair.a);
    let there = pair.b.id.clone();
    let mut archived = room("s3", vec![harness("h3", "claude", "main")]);
    archived.archived = Some(1);
    let shell = room("s4", vec![harness("h4", "shell", "sh")]);
    save(&pair.b.daemon.db, &[archived, shell]);

    for (to, code) in [
        ("s9", "not_found"),
        ("s3", "archived"),
        ("s4", "cannot_read_mail"),
    ] {
        let err = send(&state, &format!("{there}/{to}"), "hi")
            .await
            .unwrap_err();
        refused(&err, code);
    }
    let receiving = pair.b.daemon.agent_api.as_ref().unwrap();
    *receiving.test_tool_groups.lock() = Some(ToolGroups {
        mail: false,
        ..ToolGroups::default()
    });
    let err = send(&state, &format!("{there}/s2"), "hi")
        .await
        .unwrap_err();
    refused(&err, "mail_disabled");

    assert_eq!(
        actions(&pair.a, "s1", "h1", action_kind::MESSAGE_OUT),
        [] as [Value; 0]
    );

    for code in ["duplicate_id", "invalid_id", "invalid_body", "peer_scope"] {
        let pair = Pair::linked(Some((Way::AToB, Fault::Refuse(code)))).await;
        let (state, _) = sender(&pair.a);
        let err = send(&state, &format!("{}/s2", pair.b.id), "hi")
            .await
            .unwrap_err();
        refused(&err, code);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn local_mail_counts_against_a_foreign_sends_rate_cap() {
    let pair = Pair::linked(None).await;
    let (state, _) = sender(&pair.a);
    for i in 0..29 {
        let local = HarnessMessageRow {
            id: format!("local {i}"),
            room_id: "s2".to_owned(),
            harness_id: "h2".to_owned(),
            from_room_id: "s1".to_owned(),
            created_ms: crate::review::now_ms(),
            ..Default::default()
        };
        pair.a.db.insert_harness_message(&local).unwrap();
    }
    let to = format!("{}/s2", pair.b.id);
    send(&state, &to, "the thirtieth").await.unwrap();
    let err = send(&state, &to, "one more").await.unwrap_err();
    assert!(
        err.message()
            .starts_with("rate_limited: this room has sent 30 messages"),
        "{err:?}"
    );
    assert_eq!(pair.a.db.outbox_messages_sent_since("s1", 0).unwrap(), 1);
}

/// The MCP and `/api` routes of the daemon's own state, over real HTTP.
#[tokio::test(flavor = "multi_thread")]
async fn both_http_surfaces_send_across_and_notify_only_the_callers_mailbox() {
    let pair = Pair::linked(None).await;
    let (state, notified) = sender(&pair.a);
    crate::tls::install_rustls_provider();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(crate::agent_api::http::serve(listener, state));
    let token = pair.a.db.ensure_room_token("s1", 1).unwrap();
    let http = reqwest::Client::new();
    let post = async |path: &str, body: Value| -> Value {
        http.post(format!("{base}{path}"))
            .bearer_auth(&token)
            .header(auth::HARNESS_HEADER, "h1")
            .json(&body)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    };
    let call = |to: &str| {
        json!({
            "jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": { "name": "send_message", "arguments": { "to": to, "body": "hi" } }
        })
    };
    let to = format!("{}/s2", pair.b.id);

    let answer = post("/mcp", call(&to)).await;
    let text = answer["result"]["content"][0]["text"].as_str().unwrap();
    let out: Value = serde_json::from_str(text).unwrap();
    assert_eq!(out["state"], "delivered");
    assert_eq!(out["toHarnessId"], format!("{}/h2", pair.b.id));
    let out = post("/api/messages", json!({ "to": to, "body": "hi" })).await;
    assert_eq!(out["state"], "delivered");
    // Once per send, so the caller's reported status is read again.
    let own = ("s1".to_owned(), "h1".to_owned());
    assert_eq!(*notified.lock(), [own.clone(), own]);
    notified.lock().clear();

    // A local send through the same route does notify.
    post("/mcp", call("s2")).await;
    eventually("the local notification", || !notified.lock().is_empty()).await;
    assert_eq!(*notified.lock(), [("s2".to_owned(), "h2".to_owned())]);
}

/// The daemon's own agent API carries the mail wiring.
#[tokio::test(flavor = "multi_thread")]
async fn the_daemons_own_agent_api_reaches_the_link() {
    let pair = Pair::linked(None).await;
    let api = pair.a.agent_api.as_deref().expect("the agent API");
    let out = send(api, &format!("{}/s2", pair.b.id), "hi").await.unwrap();
    assert_eq!(out["state"], "delivered");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_from_room_id_of_received_mail_answers_the_sender() {
    for (way, label) in [(Way::AToB, "peer"), (Way::BToA, "side b")] {
        let pair = Pair::linked(None).await;
        let (there, _) = sender(pair.receiver(way));
        let here = pair.sender(way).identity.daemon_id.clone();
        pair.send(way, "a question").await;

        let mail = MailContext::permissive();
        let read = call_tool(&there, &caller(), "read_messages", &json!({}), &mail)
            .await
            .unwrap();
        let got = &read["messages"][0];
        assert_eq!(got["fromRoomId"], json!(format!("{here}/s1")), "{way:?}");
        assert_eq!(got["daemon"], json!({ "id": here, "hostName": label }));

        let from = got["fromRoomId"].as_str().unwrap();
        let out = send(&there, from, "an answer").await.unwrap();
        assert_eq!(out["state"], json!("delivered"), "{way:?}");
        let back = pair
            .sender(way)
            .db
            .all_harness_messages("s1", "h1")
            .unwrap();
        assert_eq!(back.len(), 1, "{way:?}");
        assert_eq!(back[0].body, "an answer");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caller_that_hangs_up_still_gets_its_message_out_row() {
    let (release, held) = oneshot::channel();
    let (handled, _first) = oneshot::channel();
    let pair = Pair::linked(Some((Way::AToB, Fault::Hold(held, handled)))).await;
    let (state, _) = sender(pair.sender(Way::AToB));
    let to = format!("{}/s2", pair.receiver(Way::AToB).identity.daemon_id);
    let hung_up = tokio::time::timeout(Duration::from_millis(200), send(&state, &to, "bye")).await;
    assert!(hung_up.is_err(), "{hung_up:?}");
    release.send(()).unwrap();
    eventually("the message_out row", || {
        actions(pair.sender(Way::AToB), "s1", "h1", action_kind::MESSAGE_OUT).len() == 1
    })
    .await;
}
