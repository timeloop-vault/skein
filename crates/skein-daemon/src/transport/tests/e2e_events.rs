//! The event subscription end to end (#796): the real dispatcher's room
//! store emits `skein://rooms-changed`, the real server stamps and replays
//! it, the real client subscribes. Changes are made through the socket too.

use serde_json::Value;
use skein_proto::request::RoomsRequest;
use skein_proto::room_commands::RoomCommand;
use skein_proto::room_mutations::{ROOMS_CHANGED_EVENT, RoomsChanged};
use skein_proto::{LoggedEvent, Replay, Request};

use super::support::within;
use super::support_e2e::{E2e, ask, execute, room};
use super::support_streams::emit;
use crate::event_seq::LOG_MAX_EVENTS;
use crate::pty::TerminalMode;

fn bare() -> E2e {
    E2e::start(TerminalMode::Raw, false)
}

async fn create(e: &E2e, client: &skein_client::Client, id: &str, name: &str) {
    let room = room(id, name, &e.work, vec![]);
    execute(client, vec![RoomCommand::CreateRoom { room }]).await;
}

async fn rename(client: &skein_client::Client, id: &str, name: &str) {
    let command = RoomCommand::RenameRoom {
        room_id: id.into(),
        name: name.into(),
    };
    execute(client, vec![command]).await;
}

/// The next live rooms-changed event.
async fn next_change(rx: &mut skein_client::EventReceiver) -> LoggedEvent {
    loop {
        let ev = within("a live event", rx.recv()).await.expect("an event");
        if ev.event == ROOMS_CHANGED_EVENT {
            return ev;
        }
    }
}

/// The payload as the app would read it; its `seq` must be the envelope's.
fn change_of(ev: &LoggedEvent) -> RoomsChanged {
    let raw: Value = serde_json::from_str(&ev.payload).unwrap();
    assert_eq!(raw["seq"], ev.seq, "the payload's seq is the event's seq");
    let change: RoomsChanged = serde_json::from_str(&ev.payload).unwrap();
    assert_eq!(change.seq, ev.seq);
    change
}

fn names(ev: &LoggedEvent) -> String {
    serde_json::to_string(&change_of(ev).changes).unwrap()
}

fn events_of(replay: Replay) -> (Vec<LoggedEvent>, u64) {
    match replay {
        Replay::Events { events, seq } => (events, seq),
        Replay::Gap { seq } => panic!("unexpected gap at {seq}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_room_change_through_the_socket_arrives_as_rooms_changed_with_its_seq() {
    let e = bare();
    let client = e.client().await;
    let (replay, mut rx) = within("subscribe", client.subscribe(client.instance_id(), 0))
        .await
        .unwrap();
    let (_, base) = events_of(replay);

    create(&e, &client, "ra", "alpha").await;
    let first = next_change(&mut rx).await;
    assert!(first.seq > base);
    assert!(names(&first).contains("alpha"), "{}", first.payload);

    rename(&client, "ra", "alpha-renamed").await;
    let second = next_change(&mut rx).await;
    assert!(second.seq > first.seq);
    assert!(
        names(&second).contains("alpha-renamed"),
        "{}",
        second.payload
    );
    assert_eq!(change_of(&second).origin, "e2e");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_client_sees_the_same_events_with_the_same_seqs() {
    let e = bare();
    let (a, b) = (e.client().await, e.client().await);
    let (_, mut rx_a) = within("a", a.subscribe(a.instance_id(), 0)).await.unwrap();
    let (_, mut rx_b) = within("b", b.subscribe(b.instance_id(), 0)).await.unwrap();
    create(&e, &a, "ra", "alpha").await;
    let (ea, eb) = (next_change(&mut rx_a).await, next_change(&mut rx_b).await);
    assert_eq!((ea.seq, &ea.payload), (eb.seq, &eb.payload));
}

#[tokio::test(flavor = "multi_thread")]
async fn reconnecting_with_since_replays_exactly_the_missed_events_then_goes_live() {
    let e = bare();
    let ctl = e.client().await;
    create(&e, &ctl, "ra", "alpha").await;

    // Client A reads up to seq S, then goes away.
    let a = e.client().await;
    let instance = a.instance_id().to_owned();
    let (_, mut rx) = within("a", a.subscribe(&instance, 0)).await.unwrap();
    rename(&ctl, "ra", "one").await;
    let seen = next_change(&mut rx).await;
    let s = seen.seq;
    drop(rx);
    drop(a);

    // Two more changes happen while it is gone.
    rename(&ctl, "ra", "two").await;
    rename(&ctl, "ra", "three").await;

    // Client B asks for everything after S, from the same daemon instance.
    let b = e.client().await;
    assert_eq!(b.instance_id(), instance);
    let (replay, mut live) = within("b", b.subscribe(&instance, s)).await.unwrap();
    let (missed, seq) = events_of(replay);
    assert_eq!(missed.len(), 2, "{missed:?}");
    assert!(missed.iter().all(|m| m.event == ROOMS_CHANGED_EVENT));
    assert!(names(&missed[0]).contains("two"));
    assert!(names(&missed[1]).contains("three"));
    assert!(missed[0].seq > s && missed[1].seq > missed[0].seq);
    assert_eq!(seq, missed[1].seq);

    // Then a live one, strictly after the replay: nothing twice.
    rename(&ctl, "ra", "four").await;
    let ev = next_change(&mut live).await;
    assert!(ev.seq > seq);
    assert!(names(&ev).contains("four"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_too_old_since_is_a_gap_the_rooms_snapshot_repairs_and_live_events_continue_after_it() {
    let e = bare();
    let ctl = e.client().await;
    let a = e.client().await;
    let instance = a.instance_id().to_owned();
    let (_, mut rx) = within("a", a.subscribe(&instance, 0)).await.unwrap();
    create(&e, &ctl, "ra", "alpha").await;
    let s = next_change(&mut rx).await.seq;
    drop(rx);
    drop(a);

    // More events than the log keeps, through the dispatcher's own sink, and
    // a real change after them.
    for n in 0..=LOG_MAX_EVENTS as u64 {
        emit(&e.d.event_seq, n);
    }
    rename(&ctl, "ra", "beta").await;

    let b = e.client().await;
    let (replay, mut live) = within("b", b.subscribe(&instance, s)).await.unwrap();
    let Replay::Gap { seq: gap } = replay else {
        panic!("expected a gap, got {replay:?}");
    };
    assert!(gap > s + LOG_MAX_EVENTS as u64);

    // The snapshot: the rooms as they are, and the seq they are valid at.
    let snapshot = ask(&b, Request::Rooms(RoomsRequest::Load)).await;
    let rooms = snapshot["rooms"].as_array().unwrap();
    let room_names: Vec<_> = rooms.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(room_names, ["beta"]);
    let valid_at = snapshot["seq"].as_u64().unwrap();
    assert!(valid_at >= gap);

    // A later change arrives live, after the snapshot.
    rename(&ctl, "ra", "gamma").await;
    let ev = next_change(&mut live).await;
    assert!(ev.seq > valid_at, "{} <= {valid_at}", ev.seq);
    assert!(names(&ev).contains("gamma"));
}
