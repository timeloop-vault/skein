//! The `mailDeliver` handler over a real database, with no network.

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::peer::{PeerCaller, PeerMailDelivered};

use super::{Delivery, Origin, receive};
use crate::agent_api::tests::{fixture, harness, room, save};
use crate::agent_api::verbs::{MAX_MESSAGE_BYTES, MAX_UNREAD_MESSAGES, MailContext, MailPolicy};
use crate::db::{Database, HarnessMessageRow, Room, action_kind};

const PEER: &str = "bbbbbbbb-2222-4222-8222-222222222222";
const OTHER: &str = "dddddddd-4444-4444-8444-444444444444";
const ID: &str = "eeeeeeee-5555-4555-8555-555555555555";

fn id(n: i64) -> String {
    format!("eeeeeeee-5555-4555-8555-{n:012}")
}

struct Rig {
    f: crate::agent_api::tests::Fixture,
    mail: MailContext,
    told: Mutex<Vec<(String, String)>>,
}

fn rooms() -> Vec<Room> {
    vec![
        room(
            "s1",
            vec![
                harness("h0", "shell", "sh"),
                harness("h1", "claude", "main"),
            ],
        ),
        room("s2", vec![harness("h2", "shell", "sh")]),
    ]
}

fn rig() -> Rig {
    let f = fixture();
    save(&f.db, &rooms());
    Rig {
        f,
        mail: MailContext::permissive(),
        told: Mutex::default(),
    }
}

/// The payload's fields, owned, so a test can change one.
struct Sent {
    daemon: &'static str,
    message_id: String,
    from: PeerCaller,
    to: String,
    body: String,
}

fn mail(message_id: &str, to: &str) -> Sent {
    Sent {
        daemon: PEER,
        message_id: message_id.to_owned(),
        from: PeerCaller {
            room_id: "s1".to_owned(),
            harness_id: Some("h1".to_owned()),
            room_name: Some("Their room".to_owned()),
            harness_name: Some("worker".to_owned()),
        },
        to: to.to_owned(),
        body: "hello".to_owned(),
    }
}

impl Rig {
    fn db(&self) -> &Database {
        &self.f.db
    }

    fn deliver(&self, sent: &Sent) -> Result<PeerMailDelivered, &'static str> {
        receive(
            self.db(),
            &self.mail,
            Origin {
                daemon_id: sent.daemon,
                label: "desk",
            },
            Delivery {
                message_id: &sent.message_id,
                from: &sent.from,
                to: &sent.to,
                body: &sent.body,
                sent_ms: 42,
            },
            &|room, harness| {
                self.told.lock().push((room.to_owned(), harness.to_owned()));
            },
        )
    }

    fn inbox(&self) -> Vec<HarnessMessageRow> {
        self.db().all_harness_messages("s1", "h1").unwrap()
    }

    fn actions(&self) -> Vec<(String, Value)> {
        self.db()
            .recent_harness_actions_by_harness("h1", 0, 100)
            .unwrap()
            .into_iter()
            .map(|a| (a.kind, serde_json::from_str(&a.payload).unwrap()))
            .collect()
    }
}

#[test]
fn a_message_is_stored_recorded_and_told_once() {
    let r = rig();
    let first = r.deliver(&mail(ID, "s1")).unwrap();
    assert_eq!(
        (first.room_id.as_str(), first.harness_id.as_str()),
        ("s1", "h1"),
        "the room's lead is the first that reads mail"
    );
    assert_eq!(first.harness_name.as_deref(), Some("main"));
    assert_eq!(r.deliver(&mail(ID, "s1")).unwrap(), first);

    let inbox = r.inbox();
    assert_eq!(inbox.len(), 1);
    let row = &inbox[0];
    assert_eq!(row.from_daemon_id.as_deref(), Some(PEER));
    assert_eq!(row.from_room_id, "s1");
    assert_eq!(row.from_harness_id.as_deref(), Some("h1"));
    assert_eq!(row.from_room_name.as_deref(), Some("Their room"));
    assert_eq!(row.from_harness_name.as_deref(), Some("worker"));
    assert_eq!((row.sent_ms, row.body.as_str()), (Some(42), "hello"));
    assert_eq!(*r.told.lock(), [("s1".to_owned(), "h1".to_owned())]);

    let actions = r.actions();
    assert_eq!(actions.len(), 1, "no message_out, no row for the resend");
    let (kind, payload) = &actions[0];
    assert_eq!(kind, action_kind::MESSAGE_IN);
    assert_eq!(
        *payload,
        serde_json::json!({
            "message_id": ID,
            "from_room_id": format!("{PEER}/s1"),
            "from_room_name": "Their room @ desk",
            "from_harness_id": format!("{PEER}/h1"),
            "from_harness_label": "worker",
            "to_room_id": "s1",
            "to_room_name": row_room_name(&r),
            "to_harness_id": "h1",
            "to_harness_label": "claude · main",
        })
    );
}

fn row_room_name(r: &Rig) -> String {
    r.db().all_rooms().unwrap()[0].name.clone()
}

#[test]
fn a_room_without_a_name_is_shown_by_its_id() {
    let r = rig();
    let mut sent = mail(ID, "h1");
    sent.from.room_name = None;
    sent.from.harness_id = None;
    r.deliver(&sent).unwrap();
    let payload = &r.actions()[0].1;
    assert_eq!(payload["from_room_name"], "s1 @ desk");
    assert_eq!(payload["from_harness_id"], Value::Null);
}

#[test]
fn each_of_the_owners_rules_refuses_with_its_code() {
    let mut r = rig();
    assert_eq!(r.deliver(&mail(ID, "s9")), Err("not_found"));
    assert_eq!(r.deliver(&mail(ID, "h9")), Err("not_found"));
    assert_eq!(r.deliver(&mail(ID, "h2")), Err("cannot_read_mail"));
    assert_eq!(r.deliver(&mail(ID, "s2")), Err("cannot_read_mail"));
    r.mail.policy = MailPolicy {
        messaging_enabled: false,
        ..MailPolicy::permissive()
    };
    assert_eq!(r.deliver(&mail(ID, "h1")), Err("mail_disabled"));
    r.mail.policy = MailPolicy::permissive();
    let mut archived = rooms();
    archived[0].archived = Some(1);
    save(r.db(), &archived);
    assert_eq!(r.deliver(&mail(ID, "s1")), Err("archived"));
    assert_eq!(r.deliver(&mail(ID, "h1")), Err("archived"));
    assert_eq!(r.inbox().len(), 0);
    assert!(r.told.lock().is_empty());
}

#[test]
fn a_malformed_id_in_any_field_is_refused() {
    let r = rig();
    let edits: [fn(&mut Sent); 8] = [
        |m| m.message_id = "m1".to_owned(),
        |m| m.message_id = ID.to_uppercase(),
        |m| m.from.room_id = "x1".to_owned(),
        |m| m.from.room_id = "s1/../x".to_owned(),
        |m| m.from.harness_id = Some("s1".to_owned()),
        |m| m.from.harness_id = Some(String::new()),
        |m| m.to = format!("{PEER}/s1"),
        |m| m.to = "main".to_owned(),
    ];
    for (n, edit) in edits.into_iter().enumerate() {
        let mut sent = mail(ID, "s1");
        edit(&mut sent);
        assert_eq!(r.deliver(&sent), Err("invalid_id"), "edit {n}");
    }
    assert_eq!(r.inbox().len(), 0);
}

#[test]
fn an_empty_or_oversize_body_is_refused() {
    let r = rig();
    for body in [String::new(), "x".repeat(MAX_MESSAGE_BYTES + 1)] {
        let mut sent = mail(ID, "h1");
        sent.body = body;
        assert_eq!(r.deliver(&sent), Err("invalid_body"));
    }
    let mut sent = mail(ID, "h1");
    sent.body = "x".repeat(MAX_MESSAGE_BYTES);
    r.deliver(&sent).unwrap();
    assert_eq!(r.inbox()[0].body, sent.body);
}

#[test]
fn an_id_of_another_sender_is_a_duplicate() {
    let r = rig();
    let local = HarnessMessageRow {
        id: id(1),
        room_id: "s1".to_owned(),
        harness_id: "h1".to_owned(),
        from_room_id: "s2".to_owned(),
        body: "local".to_owned(),
        created_ms: 1,
        ..Default::default()
    };
    r.db().insert_harness_message(&local).unwrap();
    r.deliver(&mail(&id(2), "h1")).unwrap();
    assert_eq!(r.deliver(&mail(&id(1), "h1")), Err("duplicate_id"));
    let mut other = mail(&id(2), "h1");
    other.daemon = OTHER;
    assert_eq!(r.deliver(&other), Err("duplicate_id"));
    assert_eq!(r.inbox().len(), 2);
}

#[test]
fn a_resend_is_answered_delivered_whatever_changed_since() {
    let mut r = rig();
    let first = r.deliver(&mail(&id(0), "h1")).unwrap();
    for n in 1..MAX_UNREAD_MESSAGES {
        r.deliver(&mail(&id(n), "h1")).unwrap();
    }
    assert_eq!(
        r.deliver(&mail(&id(MAX_UNREAD_MESSAGES), "h1")),
        Err("inbox_full")
    );
    assert_eq!(r.deliver(&mail(&id(0), "h1")), Ok(first.clone()));

    r.mail.policy.messaging_enabled = false;
    assert_eq!(r.deliver(&mail(&id(0), "h1")), Ok(first.clone()));
    r.mail.policy.messaging_enabled = true;
    let mut archived = rooms();
    archived[0].archived = Some(1);
    save(r.db(), &archived);
    assert_eq!(r.deliver(&mail(&id(0), "h1")), Ok(first));
    // The room is gone from the records: the stored ids, without names.
    save(r.db(), &[]);
    let gone = r.deliver(&mail(&id(0), "h9")).unwrap();
    assert_eq!(
        (gone.room_id.as_str(), gone.harness_id.as_str()),
        ("s1", "h1")
    );
    assert_eq!((gone.room_name, gone.harness_name), (None, None));
    assert_eq!(
        r.told.lock().len(),
        usize::try_from(MAX_UNREAD_MESSAGES).unwrap()
    );
}

#[test]
fn peer_names_are_cleaned_before_they_are_stored() {
    let r = rig();
    let mut sent = mail(ID, "h1");
    sent.from.room_name = Some("two\nlines\u{202e}".to_owned());
    sent.from.harness_name = Some("n".repeat(100));
    r.deliver(&sent).unwrap();
    let row = &r.inbox()[0];
    assert_eq!(row.from_room_name.as_deref(), Some("two lines"));
    assert_eq!(row.from_harness_name, Some("n".repeat(64)));
    assert_eq!(r.actions()[0].1["from_room_name"], "two lines @ desk");
}

#[test]
fn an_internal_failure_is_a_bare_code() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("skein.db");
    let db = Database::open(&path).unwrap();
    save(&db, &rooms());
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE harness_messages")
        .unwrap();
    let sent = mail(ID, "h1");
    let answer = receive(
        &db,
        &MailContext::permissive(),
        Origin {
            daemon_id: PEER,
            label: "desk",
        },
        Delivery {
            message_id: &sent.message_id,
            from: &sent.from,
            to: &sent.to,
            body: &sent.body,
            sent_ms: 1,
        },
        &|_, _| panic!("nothing was stored"),
    );
    assert_eq!(answer, Err("internal"));
}

#[test]
fn a_peer_over_its_rate_is_refused_as_rate_limited() {
    let r = rig();
    let now = crate::review::now_ms();
    for n in 0..120 {
        let row = HarnessMessageRow {
            id: id(n),
            room_id: "s1".to_owned(),
            harness_id: "h1".to_owned(),
            from_room_id: "s1".to_owned(),
            from_daemon_id: Some(PEER.to_owned()),
            body: "earlier".to_owned(),
            created_ms: now,
            read_ms: Some(now),
            ..Default::default()
        };
        r.db().insert_harness_message(&row).unwrap();
    }
    assert_eq!(r.deliver(&mail(ID, "h1")), Err("rate_limited"));
    assert!(r.told.lock().is_empty());
    assert!(r.deliver(&mail(&id(0), "h1")).is_ok());
}
