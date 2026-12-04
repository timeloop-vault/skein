//! The event subscription on the raw wire (#796): refusals, closing, and the
//! order of the response against the first event.

use std::sync::Arc;

use skein_proto::wire::{FrameKind, Subscribe};
use skein_proto::{Replay, Reply};

use super::support::{Raw, serve_on, test_endpoint, write_frame, write_request};
use super::support_streams::{
    StreamLink, emit, eventually, frame, logged, plain, raw_session, response,
};

async fn subscribe_frame(raw: &mut Raw, channel: u32, instance: &str, since: u64) {
    let body = serde_json::to_vec(&Subscribe {
        instance_id: instance.to_owned(),
        since,
    })
    .unwrap();
    write_frame(raw, FrameKind::Subscribe, channel, &body).await;
}

/// Reads the response on `channel` and decodes the replay.
async fn replay_on(raw: &mut Raw, channel: u32) -> Replay {
    let (h, payload) = frame(raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, channel));
    let Ok(Reply::Json(v)) = response(h.kind, &payload) else {
        panic!("not a replay: {}", String::from_utf8_lossy(&payload));
    };
    serde_json::from_value(v).unwrap()
}

#[tokio::test]
async fn a_second_subscribe_is_refused_and_ended_while_the_first_stays_live() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    let id = s.events.instance_id().to_owned();
    let mut raw = raw_session(s.endpoint()).await;
    subscribe_frame(&mut raw, 1, &id, 0).await;
    replay_on(&mut raw, 1).await;

    subscribe_frame(&mut raw, 3, &id, 0).await;
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 3));
    let refusal = response(h.kind, &payload);
    assert!(
        matches!(&refusal, Err(e) if e.contains("already")),
        "{refusal:?}"
    );
    let (h, payload) = frame(&mut raw).await;
    assert_eq!(
        (h.kind, h.channel, payload.len()),
        (FrameKind::StreamEnd, 3, 0)
    );

    emit(&s.events, 1);
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::Event, 1));
    assert_eq!(logged(&payload).seq, 1);
    assert_eq!(s.events.subscriber_count(), 1);
}

#[tokio::test]
async fn malformed_subscribe_json_is_refused_with_one_stream_end_and_the_connection_lives() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    let mut raw = raw_session(s.endpoint()).await;
    write_frame(&mut raw, FrameKind::Subscribe, 1, b"{not json").await;
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 1));
    let refusal = response(h.kind, &payload);
    assert!(
        matches!(&refusal, Err(e) if e.contains("malformed subscribe")),
        "{refusal:?}"
    );
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::StreamEnd, 1));
    assert_eq!(s.events.subscriber_count(), 0);

    write_request(&mut raw, 2, &plain()).await;
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 2));
}

#[tokio::test]
async fn stream_close_unsubscribes_and_a_new_subscribe_is_then_accepted() {
    let s = serve_on(test_endpoint(), StreamLink::new());
    let id = s.events.instance_id().to_owned();
    let mut raw = raw_session(s.endpoint()).await;
    subscribe_frame(&mut raw, 1, &id, 0).await;
    replay_on(&mut raw, 1).await;
    assert_eq!(s.events.subscriber_count(), 1);

    write_frame(&mut raw, FrameKind::StreamClose, 1, &[]).await;
    let (h, payload) = frame(&mut raw).await;
    assert_eq!(
        (h.kind, h.channel, payload.len()),
        (FrameKind::StreamEnd, 1, 0)
    );
    assert_eq!(s.events.subscriber_count(), 0);

    // Emitting is synchronous, so a frame it caused would be queued before
    // this request's response.
    emit(&s.events, 1);
    write_request(&mut raw, 2, &plain()).await;
    let (h, _) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::ResponseJson, 2));

    subscribe_frame(&mut raw, 3, &id, 0).await;
    let Replay::Events { events, seq } = replay_on(&mut raw, 3).await else {
        panic!("gap");
    };
    assert_eq!((events.len(), seq), (1, 1));
    emit(&s.events, 2);
    let (h, payload) = frame(&mut raw).await;
    assert_eq!((h.kind, h.channel), (FrameKind::Event, 3));
    assert_eq!(logged(&payload).seq, 2);
    eventually("one subscriber", || s.events.subscriber_count() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_response_precedes_the_first_event_with_no_gap_or_duplicate_under_a_concurrent_emitter()
{
    const PER_ROUND: u64 = 1000;
    let s = serve_on(test_endpoint(), StreamLink::new());
    let id = s.events.instance_id().to_owned();

    for round in 0..50 {
        let since = s.events.current();
        let mut raw = raw_session(s.endpoint()).await;
        let events = Arc::clone(&s.events);
        let emitter = std::thread::spawn(move || {
            for n in 0..PER_ROUND {
                emit(&events, n);
            }
        });
        subscribe_frame(&mut raw, 1, &id, since).await;

        // The very first frame is the response.
        let Replay::Events { events, seq } = replay_on(&mut raw, 1).await else {
            panic!("round {round}: gap");
        };
        let replayed: Vec<u64> = events.iter().map(|e| e.seq).collect();
        let want: Vec<u64> = (since + 1..=seq).collect();
        assert_eq!(replayed, want, "round {round}: replay");

        // Then the rest arrives live, once each, in order.
        for want in seq + 1..=since + PER_ROUND {
            let (h, payload) = frame(&mut raw).await;
            assert_eq!((h.kind, h.channel), (FrameKind::Event, 1), "round {round}");
            assert_eq!(logged(&payload).seq, want, "round {round}");
        }
        emitter.join().unwrap();
    }
}
