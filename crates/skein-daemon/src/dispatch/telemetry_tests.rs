//! Dispatcher tests for the telemetry group (#344).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{RoomsRequest, TelemetryRequest};
use skein_proto::room_commands::RoomCommand;
use skein_proto::rooms::Room;
use skein_proto::telemetry::{TelemetryGroupBy, TelemetryScope, TelemetryWindow};
use skein_proto::{Reply, Request, Response};

use super::test_support::test_dispatcher;
use super::{ConnectionOrigin, Dispatcher, RequestContext};

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn rollup(scope: TelemetryScope) -> Request {
    Request::Telemetry(TelemetryRequest::Rollup {
        scope,
        window: TelemetryWindow::All,
        group_by: TelemetryGroupBy::Room,
    })
}

/// Loads the store, creates rooms `open` and `old`, archives `old`, and
/// records one opencode step in each.
async fn seed(d: &Arc<Dispatcher>) {
    json_of(d.dispatch(Request::Rooms(RoomsRequest::Load), None).await);
    let room = |id: &str| -> Room {
        serde_json::from_value(json!({
            "id": id, "name": id, "task": "", "status": "idle",
            "badge": 0, "harnesses": [], "activeHarnessId": ""
        }))
        .unwrap()
    };
    let mut old = room("old");
    old.archived = Some(1);
    let execute = Request::Rooms(RoomsRequest::Execute {
        client_id: "c".into(),
        commands: vec![
            RoomCommand::CreateRoom { room: room("open") },
            RoomCommand::CreateRoom { room: old },
        ],
    });
    json_of(d.dispatch(execute, None).await);
    for id in ["open", "old"] {
        let payload = json!({"tokens": {"input": 1}, "cost": 0.5, "reason": "stop"});
        d.db.record_harness_action(
            id,
            id,
            1000,
            "turn_cost",
            &payload.to_string(),
            Some(id),
            None,
        )
        .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn open_rooms_leaves_an_archived_room_out() {
    let dir = tempfile::TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let before = d.dispatch(rollup(TelemetryScope::OpenRooms), None).await;
    assert_eq!(before.unwrap_err(), "the rooms are not loaded");
    seed(&d).await;

    let open = json_of(d.dispatch(rollup(TelemetryScope::OpenRooms), None).await);
    assert_eq!(open["total"]["calls"], 1);
    assert_eq!(open["buckets"][0]["key"]["roomId"], "open");
    let all = json_of(d.dispatch(rollup(TelemetryScope::AllRooms), None).await);
    assert_eq!(all["total"]["calls"], 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_remote_origin_may_ask_for_the_rollup() {
    let dir = tempfile::TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    seed(&d).await;
    let ctx = RequestContext {
        client: Some(1),
        origin: ConnectionOrigin::Remote {
            device_id: "dev".into(),
        },
    };
    let got = d
        .dispatch_with(ctx, rollup(TelemetryScope::AllRooms), None)
        .await;
    assert_eq!(json_of(got)["total"]["calls"], 2);
}
