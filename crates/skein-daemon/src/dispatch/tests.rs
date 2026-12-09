//! Dispatcher tests (#794): each rooms request through `dispatch`, the
//! refused stream, and the in-process link's non-yielding path.

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::RoomsRequest;
use skein_proto::room_mutations::RoomMutation;
use skein_proto::rooms::Room;
use skein_proto::{Reply, Request, Response};

use super::test_support::{BlockingPoolHeld, one_blocking_slot_runtime, test_dispatcher};
use super::{ClientStream, Dispatcher};
use crate::transport::{DaemonLink, InProcessLink};

fn dispatcher() -> (tempfile::TempDir, Arc<Dispatcher>) {
    let dir = tempfile::TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    (dir, d)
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

#[test]
fn request_now_names_a_request_that_would_yield() {
    let rt = one_blocking_slot_runtime();
    rt.block_on(async {
        let (_dir, d) = dispatcher();
        let link = InProcessLink::new(d);
        // Every rooms handler awaits the blocking pool. Hold its only thread, so
        // the one poll `request_now` makes is always pending (#919).
        let mut held = BlockingPoolHeld::new();
        let err = link
            .request_now(rooms_req(RoomsRequest::Flush), None)
            .unwrap_err();
        assert_eq!(err, "rooms.flush would yield; use request");
        held.release();
        // `request` runs it to completion on the same dispatcher.
        assert!(
            link.request(rooms_req(RoomsRequest::Load), None)
                .await
                .is_ok()
        );
    });
}
