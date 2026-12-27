//! Reading mail from a linked daemon (#1111), where the sender's room and
//! harness ids equal local ones.

use std::sync::Arc;

use serde_json::{Value, json};

use super::mail_send_tests::send;
use super::tests::{Fixture, caller_for, fixture, harness, room, save};
use super::verbs::{
    self, HistoryDirection, HistorySince, MailPolicy, MailReader, MessageHistoryArgs,
    ReadMessagesArgs, VerbError,
};
use crate::daemon::test_runtime;
use crate::db::HarnessMessageRow;
use crate::devices::Devices;
use crate::event_sink::EventSink;
use crate::peer_link::{PeerLinks, Timings};
use crate::peer_mail::PeerDirectory;

const OWN: &str = "00000000-0000-4000-8000-000000000001";
const PEER: &str = "aaaaaaaa-0000-4000-8000-000000000002";
const UNKNOWN: &str = "cccccccc-0000-4000-8000-000000000004";

struct Quiet;

impl EventSink for Quiet {
    fn emit_json(&self, _: &str, _: String) -> Result<(), String> {
        Ok(())
    }
}

struct Rig {
    f: Fixture,
    directory: PeerDirectory,
    _dir: tempfile::TempDir,
}

/// Room `s2` reads; `s1` is a local room whose ids the peer's sender shares.
/// Row `local` is `s1`'s, `peer` the linked daemon's, `unknown` a daemon's
/// with no stored name.
fn rig() -> Rig {
    let f = fixture();
    save(
        &f.db,
        &[
            room("s1", vec![harness("h1", "claude", "main")]),
            room("s2", vec![harness("h2", "claude", "main")]),
        ],
    );
    let dir = tempfile::tempdir().unwrap();
    let links = PeerLinks::new(
        dir.path(),
        OWN,
        Arc::new(Quiet),
        test_runtime(),
        Timings::default(),
    );
    let devices = Devices::new(Arc::clone(&f.db));
    devices.mint_peer(OWN, PEER, "desk", None, 1).unwrap();
    let directory = PeerDirectory::new(Arc::new(links), devices);
    for (n, id, daemon) in [
        (1, "local", None),
        (2, "peer", Some(PEER)),
        (3, "unknown", Some(UNKNOWN)),
    ] {
        f.db.insert_harness_message(&HarnessMessageRow {
            id: id.into(),
            room_id: "s2".into(),
            harness_id: "h2".into(),
            from_room_id: "s1".into(),
            from_harness_id: Some("h1".into()),
            body: id.into(),
            created_ms: n,
            from_daemon_id: daemon.map(str::to_owned),
            sent_ms: daemon.map(|_| 42),
            from_room_name: daemon.map(|_| "Their room".to_owned()),
            from_harness_name: daemon.map(|_| "worker".to_owned()),
            ..Default::default()
        })
        .unwrap();
    }
    Rig {
        f,
        directory,
        _dir: dir,
    }
}

impl Rig {
    fn reader(&self) -> MailReader<'_> {
        MailReader {
            daemon_id: OWN,
            directory: Some(&self.directory),
        }
    }

    fn history(&self, args: &MessageHistoryArgs) -> Result<Vec<Value>, VerbError> {
        let caller = caller_for(&self.f.db, "s2", Some("h2"));
        let out = verbs::message_history(
            &self.f.db,
            &caller,
            args,
            MailPolicy::permissive(),
            self.reader(),
        )?;
        Ok(serde_json::to_value(out).unwrap()["messages"]
            .as_array()
            .unwrap()
            .clone())
    }

    fn ids_with(&self, with: &str) -> Vec<String> {
        let args = MessageHistoryArgs {
            with: Some(with.to_owned()),
            direction: Some(HistoryDirection::Both),
            ..Default::default()
        };
        ids(&self.history(&args).unwrap())
    }
}

fn ids(messages: &[Value]) -> Vec<String> {
    messages
        .iter()
        .map(|m| m["id"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_peer_row_is_shown_with_qualified_ids_and_no_local_name() {
    let r = rig();
    let caller = caller_for(&r.f.db, "s2", Some("h2"));
    let out = verbs::read_messages(
        &r.f.db,
        &caller,
        &ReadMessagesArgs::default(),
        MailPolicy::permissive(),
        r.reader(),
    )
    .unwrap();
    let messages = serde_json::to_value(out).unwrap()["messages"].clone();
    let read_ms = messages[0]["readMs"].clone();
    assert_eq!(
        messages,
        json!([
            {
                "id": "local",
                "fromRoomId": "s1",
                "fromRoomName": "room s1",
                "fromHarnessId": "h1",
                "fromHarnessName": "claude · main",
                "body": "local",
                "createdMs": 1,
                "readMs": read_ms,
            },
            {
                "id": "peer",
                "fromRoomId": format!("{PEER}/s1"),
                "fromRoomName": "Their room",
                "fromHarnessId": format!("{PEER}/h1"),
                "fromHarnessName": "worker",
                "body": "peer",
                "createdMs": 2,
                "readMs": read_ms,
                "daemon": { "id": PEER, "hostName": "desk" },
                "sentMs": 42,
            },
            {
                "id": "unknown",
                "fromRoomId": format!("{UNKNOWN}/s1"),
                "fromRoomName": "Their room",
                "fromHarnessId": format!("{UNKNOWN}/h1"),
                "fromHarnessName": "worker",
                "body": "unknown",
                "createdMs": 3,
                "readMs": read_ms,
                "daemon": { "id": UNKNOWN },
                "sentMs": 42,
            },
        ])
    );
}

#[test]
fn history_shows_a_local_row_as_before_and_a_peer_row_with_its_daemon() {
    let r = rig();
    let messages = r.history(&MessageHistoryArgs::default()).unwrap();
    let to = json!({
        "direction": "inbound",
        "toRoomId": "s2",
        "toRoomName": "room s2",
        "toHarnessId": "h2",
        "toHarnessName": "claude · main",
    });
    let with_to = |mut m: Value| {
        for (key, value) in to.as_object().unwrap() {
            m[key] = value.clone();
        }
        m
    };
    assert_eq!(
        messages[0],
        with_to(json!({
            "id": "local",
            "fromRoomId": "s1",
            "fromRoomName": "room s1",
            "fromHarnessId": "h1",
            "fromHarnessName": "claude · main",
            "body": "local",
            "createdMs": 1,
        }))
    );
    assert_eq!(
        messages[1],
        with_to(json!({
            "id": "peer",
            "fromRoomId": format!("{PEER}/s1"),
            "fromRoomName": "Their room",
            "fromHarnessId": format!("{PEER}/h1"),
            "fromHarnessName": "worker",
            "body": "peer",
            "createdMs": 2,
            "daemon": { "id": PEER, "hostName": "desk" },
            "sentMs": 42,
        }))
    );
}

#[test]
fn history_with_matches_the_daemon_and_the_id() {
    let r = rig();
    for id in ["s1", "h1"] {
        assert_eq!(r.ids_with(id), ["local"]);
        assert_eq!(r.ids_with(&format!("{OWN}/{id}")), ["local"]);
        assert_eq!(r.ids_with(&format!("{PEER}/{id}")), ["peer"]);
        assert_eq!(
            r.ids_with(&format!("{}/{id}", PEER.to_uppercase())),
            ["peer"]
        );
        assert_eq!(r.ids_with(&format!("{UNKNOWN}/{id}")), ["unknown"]);
    }
    for bad in ["desk/s1".to_owned(), format!("{PEER}/s1/x")] {
        let args = MessageHistoryArgs {
            with: Some(bad),
            ..Default::default()
        };
        let err = r.history(&args).unwrap_err();
        assert!(matches!(err, VerbError::Refused(_)), "{err:?}");
        assert!(err.message().starts_with("invalid_id: `with`"), "{err:?}");
    }
}

#[test]
fn history_since_takes_the_id_of_a_peer_row() {
    let r = rig();
    let args = MessageHistoryArgs {
        since: Some(HistorySince::MessageId("peer".to_owned())),
        ..Default::default()
    };
    assert_eq!(ids(&r.history(&args).unwrap()), ["unknown"]);
}

#[test]
fn a_peers_room_id_is_not_the_local_rooms_outbox() {
    let r = rig();
    send(
        &r.f.db,
        &caller_for(&r.f.db, "s1", Some("h1")),
        "h2",
        "sent",
    )
    .unwrap();
    let caller = caller_for(&r.f.db, "s1", Some("h1"));
    let out = verbs::message_history(
        &r.f.db,
        &caller,
        &MessageHistoryArgs {
            direction: Some(HistoryDirection::Out),
            ..Default::default()
        },
        MailPolicy::permissive(),
        r.reader(),
    )
    .unwrap();
    let bodies: Vec<_> = out.messages.iter().map(|m| m.body.as_str()).collect();
    assert_eq!(bodies, ["local", "sent"]);
}
