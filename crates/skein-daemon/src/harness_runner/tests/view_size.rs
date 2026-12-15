//! The size a view last set is stored on the record and used by a start with
//! no view (#842).

use std::time::{Duration, Instant};

use parking_lot::Mutex;
use skein_proto::Request;
use skein_proto::request::PtyRequest;
use skein_proto::rooms::{Harness, TermSize};
use std::sync::Arc;

use super::{Fx, Recording, shell_cmd, wait_until};
use crate::dispatch::Dispatcher;
use crate::harness_runner::{EnsureOutcome, EnsureRequest};
use crate::pty::PtyEvent;
use crate::stream_sink::StreamSink;

/// Keeps the last `grid` event a view would have seen.
#[derive(Clone, Default)]
struct GridSink(Arc<Mutex<Option<(u16, u16)>>>);

impl StreamSink<PtyEvent> for GridSink {
    fn send(&self, item: PtyEvent) -> Result<(), String> {
        if let PtyEvent::Grid { rows, cols } = item {
            *self.0.lock() = Some((rows, cols));
        }
        Ok(())
    }
}

fn fixture() -> Fx {
    let fx = Fx::with_shell("claude");
    // `with_shell` records no size; `h1` runs the stand-in shell as its own cmd.
    fx.runner().set_stand_in(shell_cmd());
    fx
}

fn set_stored(fx: &Fx, size: Option<TermSize>) {
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| h.last_size = size)
        .unwrap();
}

fn record(fx: &Fx) -> Harness {
    fx.daemon
        .rooms
        .rooms()
        .into_iter()
        .find(|r| r.id == "r1")
        .unwrap()
        .harnesses
        .remove(0)
}

fn revision(fx: &Fx) -> u64 {
    fx.daemon
        .rooms
        .rooms()
        .into_iter()
        .find(|r| r.id == "r1")
        .unwrap()
        .revision
}

fn ensure_at(
    fx: &Fx,
    rows: u16,
    cols: u16,
    sink: Option<&dyn Fn() -> Box<dyn StreamSink<PtyEvent>>>,
) -> EnsureOutcome {
    fx.runner()
        .ensure_running(
            &EnsureRequest {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
                rows,
                cols,
                env_profile: None,
                restart: false,
                expect_cmd: None,
                expect_launch: None,
                run_shell: None,
                initiator: skein_proto::harness_started::StartInitiator::View,
            },
            sink.map(|s| s()),
        )
        .expect("ensure")
}

/// The grid the PTY has now, read by attaching a viewer with no size.
fn grid_of(fx: &Fx) -> (u16, u16) {
    let pty_id = fx.runner().pty_id("h1").expect("running");
    let probe = GridSink::default();
    let (_, id) = fx
        .runner()
        .pty
        .attach_viewer(&pty_id, Box::new(probe.clone()), None)
        .unwrap();
    let grid = probe.0.lock().expect("a grid event on attach");
    fx.runner().detach_view_if("h1", id);
    grid
}

fn resize(fx: &Fx, viewer: u64, rows: u16, cols: u16) {
    let d = Arc::new(Dispatcher::from_daemon(&fx.daemon));
    let id = fx.runner().pty_id("h1").expect("running");
    crate::daemon::test_runtime()
        .block_on(d.dispatch(
            Request::Pty(PtyRequest::Resize {
                id,
                rows,
                cols,
                attach_id: Some(viewer),
            }),
            None,
        ))
        .expect("resize");
}

#[test]
fn a_start_with_no_view_uses_the_stored_size() {
    let fx = fixture();
    set_stored(
        &fx,
        Some(TermSize {
            rows: 40,
            cols: 120,
        }),
    );
    ensure_at(&fx, 0, 0, None);
    assert_eq!(grid_of(&fx), (40, 120));
}

#[test]
fn a_start_with_no_view_and_nothing_stored_is_24_by_80() {
    let fx = fixture();
    ensure_at(&fx, 0, 0, None);
    assert_eq!(grid_of(&fx), (24, 80));
    fx.runner().flush_sizes(Instant::now());
    assert_eq!(record(&fx).last_size, None, "the default is not a view's");
}

#[test]
fn a_stored_size_below_the_engine_minimum_is_raised() {
    let fx = fixture();
    set_stored(&fx, Some(TermSize { rows: 0, cols: 0 }));
    ensure_at(&fx, 0, 0, None);
    assert_eq!(grid_of(&fx), (1, 2));
}

#[test]
fn a_view_ensure_with_a_size_is_stored_and_a_no_view_start_does_not_store() {
    let fx = fixture();
    let view = Recording::default();
    ensure_at(&fx, 30, 100, Some(&|| Box::new(view.clone())));
    assert_eq!(grid_of(&fx), (30, 100));
    fx.runner().flush_sizes(Instant::now());
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 30,
            cols: 100
        })
    );
}

#[test]
fn a_view_attaching_to_a_running_pty_stores_the_size_it_set() {
    let fx = fixture();
    ensure_at(&fx, 0, 0, None);
    let view = Recording::default();
    ensure_at(&fx, 33, 111, Some(&|| Box::new(view.clone())));
    assert_eq!(grid_of(&fx), (33, 111));
    fx.runner().flush_sizes(Instant::now());
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 33,
            cols: 111
        })
    );
}

#[test]
fn an_owner_resize_is_stored_and_a_non_owner_one_is_not() {
    let fx = fixture();
    let (a, b) = (Recording::default(), Recording::default());
    let owner = ensure_at(&fx, 30, 100, Some(&|| Box::new(a.clone())))
        .attach_id
        .expect("attach id");
    let other = ensure_at(&fx, 24, 80, Some(&|| Box::new(b.clone())))
        .attach_id
        .expect("attach id");
    let t0 = Instant::now();
    fx.runner().flush_sizes(t0);
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 30,
            cols: 100
        })
    );

    resize(&fx, other, 50, 200);
    fx.runner().flush_sizes(t0 + Duration::from_secs(10));
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 30,
            cols: 100
        }),
        "a non-owner's proposal is not stored"
    );

    resize(&fx, owner, 40, 120);
    fx.runner().flush_sizes(t0 + Duration::from_secs(20));
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 40,
            cols: 120
        })
    );
}

#[test]
fn a_burst_of_resizes_writes_rarely_and_ends_on_the_last_size() {
    let fx = fixture();
    set_stored(&fx, None);
    let rev0 = revision(&fx);
    let t0 = Instant::now();
    for i in 0..40u16 {
        fx.runner().note_harness_size("h1", "r1", (20 + i, 70 + i));
    }
    assert!(
        fx.runner().flush_sizes(t0).is_none(),
        "the first one is due at once"
    );
    assert_eq!(revision(&fx), rev0 + 1);
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 20 + 39,
            cols: 70 + 39
        })
    );

    for i in 40..80u16 {
        fx.runner().note_harness_size("h1", "r1", (20 + i, 70 + i));
        let next = fx
            .runner()
            .flush_sizes(t0 + Duration::from_millis(u64::from(i) * 10));
        assert!(next.is_some(), "a later one waits for its turn");
    }
    assert_eq!(revision(&fx), rev0 + 1, "no write inside the gap");

    let due = fx.runner().flush_sizes(t0 + Duration::from_secs(2));
    assert!(due.is_none());
    assert_eq!(revision(&fx), rev0 + 2);
    assert_eq!(
        record(&fx).last_size,
        Some(TermSize {
            rows: 20 + 79,
            cols: 70 + 79
        })
    );

    // The same size again writes nothing.
    fx.runner()
        .note_harness_size("h1", "r1", (20 + 79, 70 + 79));
    fx.runner().flush_sizes(t0 + Duration::from_secs(60));
    assert_eq!(revision(&fx), rev0 + 2);
}

#[test]
fn a_size_equal_to_the_stored_one_writes_nothing() {
    let fx = fixture();
    set_stored(
        &fx,
        Some(TermSize {
            rows: 30,
            cols: 100,
        }),
    );
    let rev = revision(&fx);
    fx.runner().note_harness_size("h1", "r1", (30, 100));
    fx.runner().flush_sizes(Instant::now());
    assert_eq!(revision(&fx), rev);
}

#[test]
fn the_worker_writes_a_noted_size_without_being_asked() {
    let fx = fixture();
    fx.runner().pause_worker(false);
    fx.runner().note_harness_size("h1", "r1", (31, 101));
    assert!(wait_until(|| record(&fx).last_size
        == Some(TermSize {
            rows: 31,
            cols: 101
        })));
}
