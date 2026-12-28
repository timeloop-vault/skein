//! Dispatcher tests for the `structured` group's two stream commands (#938):
//! `attach` takes a structured stream and replies the attach id, `detach`
//! takes none. The dialog and question requests are covered over a fake
//! session in `harness_runner/tests/structured/` (`requests.rs`,
//! `question_requests.rs`).

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::request::StructuredRequest;
use skein_proto::rooms::Room;
use skein_proto::structured::StructuredStreamItem;
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{ClientStream, Dispatcher};
use crate::stream_sink::StreamSink;

type Seen = Arc<Mutex<Vec<StructuredStreamItem>>>;

struct Collect(Seen);

impl StreamSink<StructuredStreamItem> for Collect {
    fn send(&self, item: StructuredStreamItem) -> Result<(), String> {
        self.0.lock().push(item);
        Ok(())
    }
}

struct UnitSink;

impl StreamSink<()> for UnitSink {
    fn send(&self, (): ()) -> Result<(), String> {
        Ok(())
    }
}

/// A dispatcher over a store with a structured claude harness `hs` and a PTY
/// claude `hp`.
fn dispatcher() -> (TempDir, Arc<Dispatcher>) {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let harness = |id: &str, front_end: Option<&str>| {
        let mut h = json!({
            "id": id, "kind": "claude", "name": id, "status": "idle",
            "model": "", "tokens": "0",
        });
        if let Some(f) = front_end {
            h["frontEnd"] = json!(f);
        }
        h
    };
    let room: Room = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "activeHarnessId": "hs",
        "harnesses": [harness("hs", Some("structured")), harness("hp", None)],
    }))
    .unwrap();
    d.rooms.fill(vec![room]).unwrap();
    (dir, d)
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn attach(harness: &str) -> Request {
    Request::Structured(StructuredRequest::Attach {
        harness_id: harness.into(),
    })
}

fn detach(harness: &str, attach_id: u64) -> Request {
    Request::Structured(StructuredRequest::Detach {
        harness_id: harness.into(),
        attach_id,
    })
}

fn structured_stream() -> (Seen, ClientStream) {
    let seen = Seen::default();
    (
        Arc::clone(&seen),
        ClientStream::Structured(Box::new(Collect(seen))),
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_needs_a_structured_stream() {
    let (_dir, d) = dispatcher();
    let none = d.dispatch(attach("hs"), None).await.unwrap_err();
    assert_eq!(none, "structured.attach needs a stream");
    let wrong = d
        .dispatch(attach("hs"), Some(ClientStream::Unit(Box::new(UnitSink))))
        .await
        .unwrap_err();
    assert_eq!(wrong, "structured.attach needs a structured stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_refuses_an_unknown_and_a_pty_harness() {
    let (_dir, d) = dispatcher();
    let (seen, stream) = structured_stream();
    let err = d.dispatch(attach("ghost"), Some(stream)).await.unwrap_err();
    assert!(err.starts_with("unknown_harness: "), "{err}");

    let (seen_pty, stream) = structured_stream();
    let err = d.dispatch(attach("hp"), Some(stream)).await.unwrap_err();
    assert!(err.starts_with("not_structured: "), "{err}");
    assert!(seen.lock().is_empty() && seen_pty.lock().is_empty());
    assert!(d.structured_stream.ids().is_empty(), "no entry was made");
}

#[tokio::test(flavor = "multi_thread")]
async fn attach_on_a_structured_harness_replies_the_id_and_the_sink_gets_attached() {
    let (_dir, d) = dispatcher();
    let (seen, stream) = structured_stream();
    let reply = json_of(d.dispatch(attach("hs"), Some(stream)).await);
    let id = reply["attachId"].as_u64().expect("an attach id");
    assert_ne!(id, 0);

    let items = seen.lock().clone();
    assert_eq!(
        items,
        [
            StructuredStreamItem::Attached {
                session_id: None,
                running: false,
                truncated: false
            },
            StructuredStreamItem::Live
        ]
    );
    // The same stream the runner publishes to: a later start reaches it.
    d.structured_stream.session_starting("hs");
    d.structured_stream.session_started("hs", "s1");
    assert!(matches!(
        seen.lock().last(),
        Some(StructuredStreamItem::Started { seq: 1, .. })
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn detach_takes_no_stream_and_removes_the_subscriber() {
    let (_dir, d) = dispatcher();
    let (seen, stream) = structured_stream();
    let id = json_of(d.dispatch(attach("hs"), Some(stream)).await)["attachId"]
        .as_u64()
        .unwrap();

    let err = d
        .dispatch(
            detach("hs", id),
            Some(ClientStream::Unit(Box::new(UnitSink))),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "structured.detach does not take a stream");
    assert!(
        !d.structured_stream.ids().is_empty() && seen.lock().len() == 2,
        "the refused detach changed nothing"
    );

    assert_eq!(
        json_of(d.dispatch(detach("hs", id), None).await),
        Value::Null
    );
    let before = seen.lock().len();
    d.structured_stream.session_starting("hs");
    d.structured_stream.session_started("hs", "s1");
    assert_eq!(seen.lock().len(), before, "detached: nothing more arrives");
    // Detaching again, or an id nobody has, is still a plain success.
    assert_eq!(
        json_of(d.dispatch(detach("hs", id), None).await),
        Value::Null
    );
}
