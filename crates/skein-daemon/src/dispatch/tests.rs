//! Dispatcher tests (#794): each rooms request through `dispatch`, the
//! refused stream, and the in-process link's non-yielding path.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::RoomsRequest;
use skein_proto::room_mutations::RoomMutation;
use skein_proto::rooms::Room;
use skein_proto::{Reply, Request, Response};

use super::{ClientStream, Dispatcher};
use crate::boot_resume::BootResume;
use crate::db::test_support::fresh_db;
use crate::event_sink::{EventSink, SharedEventSink};
use crate::room_store::RoomStore;
use crate::transport::{DaemonLink, InProcessLink};

struct NoopSink;

impl EventSink for NoopSink {
    fn emit_json(&self, _event: &str, _payload: String) -> Result<(), String> {
        Ok(())
    }
}

fn dispatcher() -> (tempfile::TempDir, Dispatcher) {
    let (dir, db) = fresh_db();
    let db = Arc::new(db);
    let events: SharedEventSink = Arc::new(NoopSink);
    let rooms = RoomStore::new(Arc::clone(&db), events);
    let boot = Arc::new(BootResume::detached());
    (
        dir,
        Dispatcher::new(db, rooms, boot, crate::watcher::WatcherManager::new()),
    )
}

fn room(id: &str) -> Room {
    serde_json::from_value(json!({
        "id": id, "name": id, "task": "", "status": "idle",
        "badge": 0, "harnesses": [], "activeHarnessId": ""
    }))
    .unwrap()
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn rooms_req(r: RoomsRequest) -> Request {
    Request::Rooms(r)
}

#[tokio::test(flavor = "multi_thread")]
async fn rooms_requests_round_trip_through_the_dispatcher() {
    let (_dir, d) = dispatcher();

    // Refused until a load filled the store.
    let apply = || RoomsRequest::Apply {
        client_id: "c".into(),
        mutations: vec![RoomMutation::CreateRoom { room: room("r1") }],
    };
    assert!(d.dispatch(rooms_req(apply()), None).await.is_err());

    let loaded = json_of(d.dispatch(rooms_req(RoomsRequest::Load), None).await);
    assert_eq!(loaded["rooms"], json!([]));
    assert!(loaded.get("skipped").is_some());
    assert!(loaded.get("firstLoad").is_none());

    let applied = json_of(d.dispatch(rooms_req(apply()), None).await);
    assert_eq!(applied["skipped"], json!([]));

    let executed = json_of(
        d.dispatch(
            rooms_req(RoomsRequest::Execute {
                client_id: "c".into(),
                commands: vec![],
            }),
            None,
        )
        .await,
    );
    assert!(executed.is_object());

    let flushed = json_of(d.dispatch(rooms_req(RoomsRequest::Flush), None).await);
    assert_eq!(flushed, Value::Null);

    let again = json_of(d.dispatch(rooms_req(RoomsRequest::Load), None).await);
    assert_eq!(again["rooms"][0]["id"], "r1");
}

#[tokio::test]
async fn a_stream_for_a_request_that_takes_none_is_refused() {
    struct Sink;
    impl crate::stream_sink::StreamSink<()> for Sink {
        fn send(&self, (): ()) -> Result<(), String> {
            Ok(())
        }
    }
    let (_dir, d) = dispatcher();
    let err = d
        .dispatch(
            rooms_req(RoomsRequest::Flush),
            Some(ClientStream::Unit(Box::new(Sink))),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "rooms.flush does not take a stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn request_now_names_a_request_that_would_yield() {
    let (_dir, d) = dispatcher();
    let link = InProcessLink::new(Arc::new(d));
    // Every rooms handler awaits the blocking pool, so it cannot finish in one poll.
    let err = link
        .request_now(rooms_req(RoomsRequest::Flush), None)
        .unwrap_err();
    assert_eq!(err, "rooms.flush would yield; use request");
    // `request` runs it to completion on the same dispatcher.
    assert!(
        link.request(rooms_req(RoomsRequest::Load), None)
            .await
            .is_ok()
    );
}
