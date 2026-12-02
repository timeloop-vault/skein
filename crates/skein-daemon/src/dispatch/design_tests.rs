//! Dispatcher tests for the design group (#794).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::DesignRequest;
use skein_proto::{Reply, Request};
use tempfile::TempDir;

use super::test_support::test_dispatcher;
use super::{ClientStream, Dispatcher};
use crate::transport::{DaemonLink, InProcessLink};

struct PtyOut;

impl crate::stream_sink::StreamSink<crate::pty::PtyEvent> for PtyOut {
    fn send(&self, _item: crate::pty::PtyEvent) -> Result<(), String> {
        Ok(())
    }
}

struct UnitSink;

impl crate::stream_sink::StreamSink<()> for UnitSink {
    fn send(&self, _item: ()) -> Result<(), String> {
        Ok(())
    }
}

fn design(r: DesignRequest) -> Request {
    Request::Design(r)
}

fn with_room(room_dir: &std::path::Path) -> (TempDir, Dispatcher) {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let room = serde_json::from_value(json!({
        "id": "r1", "name": "r1", "task": "", "status": "idle", "badge": 0,
        "harnesses": [], "activeHarnessId": "", "cwd": room_dir.to_string_lossy()
    }))
    .unwrap();
    d.db.save_all(&[room]).unwrap();
    (dir, d)
}

#[tokio::test(flavor = "multi_thread")]
async fn list_entries_on_an_unknown_room_is_the_old_error() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let err = d
        .dispatch(
            design(DesignRequest::ListEntries {
                room_id: "nope".into(),
            }),
            None,
        )
        .await
        .unwrap_err();
    assert_eq!(err, "unknown room nope");
}

#[tokio::test(flavor = "multi_thread")]
async fn preview_base_on_an_unknown_room_is_the_old_error() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let bound = d.preview_endpoint.port().is_ok();
    let err = d
        .dispatch(
            design(DesignRequest::PreviewBase {
                room_id: "nope".into(),
            }),
            None,
        )
        .await
        .unwrap_err();
    if bound {
        assert_eq!(err, "unknown room nope");
    } else {
        assert!(
            err.starts_with("design preview server is not running"),
            "{err}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn watch_start_needs_a_unit_stream() {
    let dir = TempDir::new().unwrap();
    let d = test_dispatcher(dir.path());
    let watch = || {
        design(DesignRequest::WatchStart {
            room_id: "r".into(),
        })
    };
    let err = d.dispatch(watch(), None).await.unwrap_err();
    assert_eq!(err, "design.watchStart needs a stream");

    let err = d
        .dispatch(watch(), Some(ClientStream::Pty(Box::new(PtyOut))))
        .await
        .unwrap_err();
    assert_eq!(err, "design.watchStart needs a unit stream");

    let err = d
        .dispatch(
            design(DesignRequest::ListEntries {
                room_id: "r".into(),
            }),
            Some(ClientStream::Unit(Box::new(UnitSink))),
        )
        .await
        .unwrap_err();
    assert_eq!(err, "design.listEntries does not take a stream");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sync_requests_complete_under_request_now() {
    let room_dir = TempDir::new().unwrap();
    let (_db, d) = with_room(room_dir.path());
    let bound = d.preview_endpoint.port().is_ok();
    let link = InProcessLink::new(Arc::new(d));

    let base = link.request_now(
        design(DesignRequest::PreviewBase {
            room_id: "r1".into(),
        }),
        None,
    );
    if bound {
        let Ok(Reply::Json(Value::String(url))) = base else {
            panic!("not a url: {base:?}");
        };
        assert!(url.starts_with("http://127.0.0.1:"), "{url}");
        assert!(url.contains("/preview/") && url.ends_with('/'), "{url}");
    } else {
        assert!(base.is_err());
    }

    let id = link
        .request_now(
            design(DesignRequest::WatchStart {
                room_id: "r1".into(),
            }),
            Some(ClientStream::Unit(Box::new(UnitSink))),
        )
        .unwrap();
    assert!(matches!(id, Reply::Json(Value::String(_))));

    let err = link
        .request_now(
            design(DesignRequest::WatchStart {
                room_id: "nope".into(),
            }),
            Some(ClientStream::Unit(Box::new(UnitSink))),
        )
        .unwrap_err();
    assert_eq!(err, "unknown room nope");
}
