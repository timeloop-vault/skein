//! A view that attaches again without detaching (#886): a reloaded webview
//! keeps its old per-attach stream open on the same connection and sends a
//! fresh `EnsureRunning`. The frame hub must not keep both viewers.

use std::time::Duration;

use super::support_e2e::{Attached, E2e, ask, detach, until};

/// Reads whatever arrives for a moment; panics if the daemon ended the stream.
async fn stays_open(a: &mut Attached, what: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(300);
    while let Ok(next) = tokio::time::timeout_at(deadline, a.rx.recv()).await {
        assert!(next.is_some(), "{what}: the stream ended");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_reattach_on_the_same_connection_replaces_the_old_viewer() {
    let e = E2e::start(true);
    let client = e.client().await;
    let mut first = Attached::open(&client, 24, 80).await;
    let pty_id = first.pty_id.clone();
    assert_eq!(e.d.pty.viewer_count(&pty_id), 1);

    // The reload: no detach, the first stream stays open.
    let mut second = Attached::open(&client, 30, 100).await;
    assert_eq!(second.pty_id, pty_id);
    assert_ne!(second.attach_id, first.attach_id);

    // Give a fix time to act, then count what the hub holds.
    until("the second view is attached", || {
        e.d.pty.attach_id(&pty_id) == Some(second.attach_id)
    })
    .await;
    let count = e.d.pty.viewer_count(&pty_id);
    assert_eq!(
        count, 1,
        "the old viewer must be replaced, not kept (viewers: {count})"
    );
    first.ended().await;
    second
        .read_until("its own grid", |a| a.grids.contains(&(30, 100)))
        .await;
    assert_eq!(second.grids.first(), Some(&(30, 100)));
}

#[tokio::test(flavor = "multi_thread")]
async fn attaches_from_two_connections_both_stay() {
    let e = E2e::start(true);
    let (ca, cb) = (e.client().await, e.client().await);
    let a = Attached::open(&ca, 24, 80).await;
    let b = Attached::open(&cb, 30, 100).await;
    assert_eq!(a.pty_id, b.pty_id);
    assert_eq!(e.d.pty.viewer_count(&a.pty_id), 2);
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert_eq!(e.d.pty.viewer_count(&a.pty_id), 2, "and it stays two");
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_the_streams_drops_the_viewers() {
    let e = E2e::start(true);
    let (ca, cb) = (e.client().await, e.client().await);
    let a = Attached::open(&ca, 24, 80).await;
    let b = Attached::open(&cb, 30, 100).await;
    let pty_id = a.pty_id.clone();
    assert_eq!(e.d.pty.viewer_count(&pty_id), 2);

    drop(a);
    drop(ca);
    until("one viewer is left", || e.d.pty.viewer_count(&pty_id) == 1).await;
    drop(b);
    drop(cb);
    until("no viewer is left", || e.d.pty.viewer_count(&pty_id) == 0).await;
    assert!(e.d.pty.is_alive(&pty_id));
}

/// Reads until the stream ends (true) or `ms` pass with it still open.
async fn ends_within(a: &mut Attached, ms: u64) -> bool {
    let deadline = tokio::time::Instant::now() + Duration::from_millis(ms);
    loop {
        match tokio::time::timeout_at(deadline, a.rx.recv()).await {
            Ok(Some(_)) => {}
            Ok(None) => return true,
            Err(_) => return false,
        }
    }
}

// Which request wins is the later one by stream open order, proven at hub level in pty/frames/hub_reattach_tests.rs; over the socket the two opens cannot be ordered deterministically.
#[tokio::test(flavor = "multi_thread")]
async fn of_two_concurrent_ensures_on_one_connection_only_one_view_stays() {
    let e = E2e::start(true);
    let client = e.client().await;
    // Neither request waits for the other's answer.
    let (mut a, mut b) = tokio::join!(
        Attached::open(&client, 24, 80),
        Attached::open(&client, 30, 100)
    );
    assert_eq!(a.pty_id, b.pty_id);
    assert_ne!(a.attach_id, b.attach_id);
    let pty_id = a.pty_id.clone();
    until("one viewer is left", || e.d.pty.viewer_count(&pty_id) == 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.d.pty.viewer_count(&pty_id), 1, "and it stays one");
    let (a_ended, b_ended) = (
        ends_within(&mut a, 500).await,
        ends_within(&mut b, 500).await,
    );
    assert!(
        a_ended != b_ended,
        "exactly one stream ends ({a_ended}, {b_ended})"
    );
    stays_open(if a_ended { &mut b } else { &mut a }, "the survivor").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn three_reloads_in_a_row_keep_only_the_last_view() {
    let e = E2e::start(true);
    let client = e.client().await;
    let mut views = Vec::new();
    for n in 0..4u16 {
        let view = Attached::open(&client, 24 + n, 80).await;
        let pty_id = view.pty_id.clone();
        views.push(view);
        let last = views.last().expect("a view").attach_id;
        until("the newest view is the one attached", || {
            e.d.pty.attach_id(&pty_id) == Some(last) && e.d.pty.viewer_count(&pty_id) == 1
        })
        .await;
    }
    let last = views.pop().expect("the last view");
    for old in &mut views {
        old.ended().await;
    }
    let mut last = last;
    stays_open(&mut last, "the last view").await;
    assert_eq!(e.d.pty.viewer_count(&last.pty_id), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_pty_keeps_the_other_connections_view_when_the_first_reattaches() {
    let e = E2e::start(true);
    let (ca, cb) = (e.client().await, e.client().await);
    let mut a_old = Attached::open(&ca, 24, 80).await;
    let old_pty = a_old.pty_id.clone();

    // The PTY is replaced; A's stream on the old one stays open on A's side.
    e.d.harness_runner.stop_harness(super::support_e2e::HARNESS);
    until("the old PTY has no viewer", || {
        e.d.pty.viewer_count(&old_pty) == 0
    })
    .await;
    let mut b = Attached::open(&cb, 30, 100).await;
    let pty_id = b.pty_id.clone();
    assert_eq!(e.d.pty.viewer_count(&pty_id), 1);

    let mut a_new = Attached::open(&ca, 40, 120).await;
    assert_eq!(a_new.pty_id, pty_id);
    until("both views are attached", || {
        e.d.pty.viewer_count(&pty_id) == 2
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.d.pty.viewer_count(&pty_id), 2, "and it stays two");
    assert_eq!(e.d.pty.attach_id(&pty_id), Some(a_new.attach_id));
    stays_open(&mut b, "B's view").await;
    stays_open(&mut a_new, "A's new view").await;
    a_old.ended().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_late_detach_of_an_evicted_view_leaves_the_new_one() {
    let e = E2e::start(true);
    let client = e.client().await;
    let mut first = Attached::open(&client, 24, 80).await;
    let mut second = Attached::open(&client, 30, 100).await;
    let pty_id = first.pty_id.clone();
    until("one viewer is left", || e.d.pty.viewer_count(&pty_id) == 1).await;
    first.ended().await;

    // The reloaded page's old half sends its detach late.
    ask(&client, detach(Some(first.attach_id))).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(e.d.pty.viewer_count(&pty_id), 1);
    assert_eq!(e.d.pty.attach_id(&pty_id), Some(second.attach_id));
    stays_open(&mut second, "the second view").await;
}
