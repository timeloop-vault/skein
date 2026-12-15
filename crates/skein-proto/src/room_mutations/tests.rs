use super::*;
use serde_json::{Value, json};

fn room() -> Room {
    serde_json::from_value(
        json!({"id":"r1","name":"r","task":"","status":"idle","badge":0,
        "harnesses":[],"activeHarnessId":""}),
    )
    .unwrap()
}

fn roundtrip<T: Serialize + for<'de> Deserialize<'de>>(v: &T) -> Value {
    let a = serde_json::to_value(v).unwrap();
    let back: T = serde_json::from_value(a.clone()).unwrap();
    assert_eq!(serde_json::to_value(&back).unwrap(), a);
    a
}

fn tag_and_keys(v: &Value) -> (String, Vec<String>) {
    let o = v.as_object().unwrap();
    let mut keys: Vec<String> = o.keys().cloned().collect();
    keys.sort();
    (o["type"].as_str().unwrap().to_string(), keys)
}

#[test]
fn change_variants_use_the_contract_tags_and_fields() {
    let cases: Vec<(RoomChange, &str, Vec<&str>)> = vec![
        (
            RoomChange::RoomPut { room: room() },
            "roomPut",
            vec!["room", "type"],
        ),
        (
            RoomChange::RoomRemoved {
                room_id: "r1".into(),
            },
            "roomRemoved",
            vec!["roomId", "type"],
        ),
        (
            RoomChange::RoomsOrder {
                room_ids: vec!["r1".into()],
            },
            "roomsOrder",
            vec!["roomIds", "type"],
        ),
    ];
    for (c, tag, keys) in cases {
        let (t, k) = tag_and_keys(&roundtrip(&c));
        assert_eq!(t, tag);
        assert_eq!(k, keys, "{tag}");
    }
}

#[test]
fn envelope_types_are_camel_case() {
    let ev = RoomsChanged {
        origin: "c1".into(),
        changes: vec![RoomChange::RoomRemoved {
            room_id: "r1".into(),
        }],
        seq: 0,
    };
    assert_eq!(
        roundtrip(&ev),
        json!({"origin":"c1","changes":[{"type":"roomRemoved","roomId":"r1"}],"seq":0})
    );
    // An old blob with no seq still parses.
    let old: RoomsChanged = serde_json::from_value(json!({"origin":"c1","changes":[]})).unwrap();
    assert_eq!(old.seq, 0);
}
