//! `subscribe_into` against a real socket server whose `SeqEventSink` the
//! tests emit into.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_daemon::event_sink::EventSink;

use super::*;
use crate::socket_test_support::{TestServer, wait_until};

/// Records what is emitted; the first `fail_next` emits are refused.
#[derive(Default)]
struct RecordingEvents {
    events: Mutex<Vec<(String, Value)>>,
    attempts: AtomicUsize,
    fail_next: AtomicUsize,
}

impl RecordingEvents {
    fn recorded(&self) -> Vec<(String, Value)> {
        self.events.lock().clone()
    }

    fn wait_len(&self, n: usize) -> impl std::future::Future<Output = ()> + '_ {
        wait_until("forwarded events", move || self.events.lock().len() >= n)
    }
}

impl EventSink for RecordingEvents {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        let refuse = self
            .fail_next
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        if refuse {
            return Err("sink refused".to_owned());
        }
        let value = serde_json::from_str(&payload).map_err(|e| e.to_string())?;
        self.events.lock().push((event.to_owned(), value));
        Ok(())
    }
}

fn emit(server: &TestServer, event: &str, n: u64) {
    server
        .events
        .emit_json(event, json!({ "n": n }).to_string())
        .unwrap();
}

/// What a forwarded event looks like once the daemon stamped it.
fn stamped(event: &str, n: u64, seq: u64) -> (String, Value) {
    (event.to_owned(), json!({ "n": n, "seq": seq }))
}

async fn finished(task: tokio::task::JoinHandle<u64>) -> u64 {
    tokio::time::timeout(Duration::from_secs(10), task)
        .await
        .expect("the forwarding task did not finish")
        .unwrap()
}

#[tokio::test]
async fn replays_in_seq_order_then_forwards_live_events() {
    let mut server = TestServer::start();
    let client = server.connect().await;
    emit(&server, "rooms-changed", 1);
    emit(&server, "harness-phase", 2);
    emit(&server, "rooms-changed", 3);
    let sink = Arc::new(RecordingEvents::default());

    let sub = subscribe_into(
        &client,
        server.events.instance_id(),
        0,
        Arc::clone(&sink) as SharedEventSink,
        &tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();

    assert!(!sub.gap);
    assert_eq!(sub.seq, server.events.current());
    assert_eq!(sub.seq, 3);
    assert_eq!(
        sink.recorded(),
        vec![
            stamped("rooms-changed", 1, 1),
            stamped("harness-phase", 2, 2),
            stamped("rooms-changed", 3, 3),
        ]
    );

    emit(&server, "harness-phase", 4);
    sink.wait_len(4).await;
    assert_eq!(sink.recorded()[3], stamped("harness-phase", 4, 4));

    server.kill();
    assert_eq!(finished(sub.task).await, 4);
}

#[tokio::test]
async fn replays_only_what_follows_since() {
    let server = TestServer::start();
    let client = server.connect().await;
    emit(&server, "e", 1);
    emit(&server, "e", 2);
    emit(&server, "e", 3);
    let sink = Arc::new(RecordingEvents::default());

    let sub = subscribe_into(
        &client,
        server.events.instance_id(),
        1,
        Arc::clone(&sink) as SharedEventSink,
        &tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();

    assert!(!sub.gap);
    assert_eq!(sub.seq, 3);
    assert_eq!(
        sink.recorded(),
        vec![stamped("e", 2, 2), stamped("e", 3, 3)]
    );
}

#[tokio::test]
async fn a_wrong_instance_id_is_a_gap_with_no_replay_but_live_events_flow() {
    let server = TestServer::start();
    let client = server.connect().await;
    emit(&server, "e", 1);
    emit(&server, "e", 2);
    let sink = Arc::new(RecordingEvents::default());

    let sub = subscribe_into(
        &client,
        "another-daemon-run",
        0,
        Arc::clone(&sink) as SharedEventSink,
        &tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();

    assert!(sub.gap);
    assert_eq!(sub.seq, 2);
    assert_eq!(sink.recorded().len(), 0);

    emit(&server, "e", 3);
    sink.wait_len(1).await;
    assert_eq!(sink.recorded(), vec![stamped("e", 3, 3)]);
}

#[tokio::test]
async fn the_task_returns_the_replay_seq_when_the_connection_drops_without_live_events() {
    let mut server = TestServer::start();
    let client = server.connect().await;
    emit(&server, "e", 1);
    emit(&server, "e", 2);
    let sink = Arc::new(RecordingEvents::default());

    let sub = subscribe_into(
        &client,
        server.events.instance_id(),
        0,
        Arc::clone(&sink) as SharedEventSink,
        &tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();
    assert_eq!(sub.seq, 2);

    server.kill();
    assert_eq!(finished(sub.task).await, 2);
}

#[tokio::test]
async fn a_sink_error_does_not_stop_forwarding() {
    let server = TestServer::start();
    let client = server.connect().await;
    emit(&server, "e", 1);
    let sink = Arc::new(RecordingEvents::default());

    // The replayed event is refused, and subscribing still succeeds.
    sink.fail_next.store(1, Ordering::SeqCst);
    let sub = subscribe_into(
        &client,
        server.events.instance_id(),
        0,
        Arc::clone(&sink) as SharedEventSink,
        &tokio::runtime::Handle::current(),
    )
    .await
    .unwrap();
    assert!(!sub.gap);
    assert_eq!(sub.seq, 1);
    assert_eq!(sink.recorded().len(), 0);

    // A refused live event is skipped; the next one still arrives.
    sink.fail_next.store(1, Ordering::SeqCst);
    emit(&server, "e", 2);
    wait_until("the refused attempt", || {
        sink.attempts.load(Ordering::SeqCst) == 2
    })
    .await;
    emit(&server, "e", 3);
    sink.wait_len(1).await;
    assert_eq!(sink.recorded(), vec![stamped("e", 3, 3)]);
    assert_eq!(sink.attempts.load(Ordering::SeqCst), 3);
}
