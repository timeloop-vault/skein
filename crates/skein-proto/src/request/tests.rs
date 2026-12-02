use serde_json::json;

use super::*;
use crate::room_mutations::RoomMutation;

fn round_trip(r: &Request) -> serde_json::Value {
    let v = serde_json::to_value(r).unwrap();
    let back: Request = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), v);
    v
}

#[test]
fn unit_requests_pin_the_wire_tag_shape() {
    assert_eq!(
        round_trip(&Request::Rooms(RoomsRequest::Load)),
        json!({"group": "rooms", "request": {"type": "load"}})
    );
    assert_eq!(
        round_trip(&Request::Rooms(RoomsRequest::Flush)),
        json!({"group": "rooms", "request": {"type": "flush"}})
    );
}

#[test]
fn field_requests_use_camel_case_fields() {
    let v = round_trip(&Request::Rooms(RoomsRequest::Execute {
        client_id: "c1".into(),
        commands: vec![],
    }));
    assert_eq!(
        v,
        json!({"group": "rooms", "request": {"type": "execute", "clientId": "c1", "commands": []}})
    );
    let apply: Request = serde_json::from_value(json!({
        "group": "rooms",
        "request": {"type": "apply", "clientId": "c2",
            "mutations": [{"type": "removeRoom", "roomId": "r1"}]}
    }))
    .unwrap();
    let Request::Rooms(RoomsRequest::Apply {
        client_id,
        mutations,
    }) = &apply
    else {
        panic!("not apply: {apply:?}");
    };
    assert_eq!(client_id, "c2");
    assert!(matches!(mutations[0], RoomMutation::RemoveRoom { .. }));
    assert_eq!(apply.name(), "rooms.apply");
}

#[test]
fn reply_round_trips() {
    for r in [Reply::Json(json!({"a": 1})), Reply::Bytes(vec![1, 2, 3])] {
        let back: Reply = serde_json::from_value(serde_json::to_value(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}
