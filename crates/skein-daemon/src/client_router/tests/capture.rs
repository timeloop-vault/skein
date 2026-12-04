//! Screenshots through the router: local first, then peers in order.

use std::sync::Arc;

use skein_proto::request::Reply;
use skein_proto::wire::{Capability, ClientKind};

use super::support::{FakeLocal, peer, png, router};
use crate::agent_api::client::{Rect, Shot, WebviewCapture};
use crate::client_router::{ClientRouter, Responder};

const C: [Capability; 1] = [Capability::Capture];
const RECT: Rect = Rect {
    x: 1.0,
    y: 2.0,
    width: 30.0,
    height: 40.0,
};

fn start(r: &Arc<ClientRouter>) -> tokio::sync::oneshot::Receiver<Result<Shot, String>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let started = r.capture(
        RECT,
        2.0,
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    );
    assert!(started.is_ok(), "{started:?}");
    rx
}

#[tokio::test(start_paused = true)]
async fn the_attached_local_client_captures_first() {
    let local = FakeLocal::new(true);
    *local.capture_result.lock() = Some(Ok(Shot {
        png: png(5, 6),
        width: 5,
        height: 6,
    }));
    let r = router(&local);
    let (p, _h) = peer(&r, ClientKind::App, &C);
    let shot = start(&r).await.unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (5, 6));
    assert_eq!(p.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn an_unattached_local_client_is_skipped() {
    let local = FakeLocal::new(false);
    let r = router(&local);
    let (p, h) = peer(&r, ClientKind::App, &C);
    let rx = start(&r);
    p.answer(&h, 0, Ok(Reply::Bytes(png(640, 480)))).await;
    let shot = rx.await.unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (640, 480));
    assert_eq!(*local.captures.lock(), 0);
}

#[tokio::test(start_paused = true)]
async fn peers_are_tried_in_order_until_one_captures() {
    let r = router(&FakeLocal::new(false));
    let (a, ha) = peer(&r, ClientKind::App, &C);
    let (b, hb) = peer(&r, ClientKind::App, &C);
    let (c, _hc) = peer(&r, ClientKind::App, &C);
    let rx = start(&r);
    a.answer(&ha, 0, Err("no window".to_owned())).await;
    b.answer(&hb, 0, Ok(Reply::Bytes(png(10, 20)))).await;
    let shot = rx.await.unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (10, 20));
    assert_eq!(c.calls(), 0, "the third peer is never asked");
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_is_not_a_png_fails_the_capture() {
    let r = router(&FakeLocal::new(false));
    let (p, h) = peer(&r, ClientKind::App, &C);
    let rx = start(&r);
    p.answer(&h, 0, Ok(Reply::Bytes(vec![1, 2, 3]))).await;
    let err = rx.await.unwrap().unwrap_err();
    assert!(err.contains("not a PNG"), "{err}");
}

#[test]
fn nobody_to_capture_is_an_error_at_once() {
    let r = router(&FakeLocal::new(false));
    let (_p, _h) = peer(&r, ClientKind::Tray, &[Capability::Design]);
    let err = r.capture(RECT, 1.0, Box::new(|_| {})).unwrap_err();
    assert_eq!(err, "no client can capture");
}

#[test]
fn a_local_client_that_cannot_start_is_the_error_when_no_peer_can() {
    let local = FakeLocal::new(true);
    let r = router(&local);
    let err = r.capture(RECT, 1.0, Box::new(|_| {})).unwrap_err();
    assert_eq!(err, "local cannot capture");
}

#[tokio::test(start_paused = true)]
async fn a_local_failure_delivered_through_done_falls_to_the_peers() {
    let local = FakeLocal::new(true);
    // The fake calls `done` with the error and reports the start as fine, as
    // the Tauri capture does when it fails after it began.
    *local.capture_result.lock() = Some(Err("webview gone".to_owned()));
    let r = router(&local);
    let (p, h) = peer(&r, ClientKind::App, &C);
    let rx = start(&r);
    p.answer(&h, 0, Ok(Reply::Bytes(png(7, 8)))).await;
    let shot = rx.await.unwrap().unwrap();
    assert_eq!((shot.width, shot.height), (7, 8));
}

#[tokio::test(start_paused = true)]
async fn a_local_failure_with_no_peer_is_the_error() {
    let local = FakeLocal::new(true);
    *local.capture_result.lock() = Some(Err("webview gone".to_owned()));
    let r = router(&local);
    let err = start(&r).await.unwrap().unwrap_err();
    assert_eq!(err, "webview gone");
}

#[tokio::test(start_paused = true)]
async fn capture_from_asks_exactly_the_named_peer() {
    let r = router(&FakeLocal::new(false));
    let (a, _ha) = peer(&r, ClientKind::App, &C);
    let (b, hb) = peer(&r, ClientKind::App, &C);
    let (tx, rx) = tokio::sync::oneshot::channel();
    r.capture_from(
        Responder::Peer(hb.id()),
        RECT,
        2.0,
        Box::new(move |result| {
            let _ = tx.send(result);
        }),
    )
    .unwrap();
    b.answer(&hb, 0, Ok(Reply::Bytes(png(3, 4)))).await;
    assert_eq!(rx.await.unwrap().unwrap().width, 3);
    assert_eq!(a.calls(), 0);
}

#[tokio::test(start_paused = true)]
async fn capture_from_never_falls_back_to_another_client() {
    let local = FakeLocal::new(true);
    *local.capture_result.lock() = Some(Ok(Shot {
        png: png(1, 1),
        width: 1,
        height: 1,
    }));
    let r = router(&local);
    let (_a, _ha) = peer(&r, ClientKind::App, &C);
    let (_b, hb) = peer(&r, ClientKind::App, &C);
    let (_t, ht) = peer(&r, ClientKind::Tray, &[Capability::Design]);
    let gone = hb.id();
    drop(hb);
    for responder in [Responder::Peer(gone), Responder::Peer(ht.id())] {
        let err = r
            .capture_from(responder, RECT, 1.0, Box::new(|_| {}))
            .unwrap_err();
        assert!(crate::client_router::is_unavailable(&err), "{err}");
    }
    local
        .attached
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let err = r
        .capture_from(Responder::Local, RECT, 1.0, Box::new(|_| {}))
        .unwrap_err();
    assert!(crate::client_router::is_unavailable(&err), "{err}");
    assert_eq!(*local.captures.lock(), 0);
}
