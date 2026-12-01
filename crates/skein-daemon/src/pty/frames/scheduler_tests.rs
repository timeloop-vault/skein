//! The scheduler against a recording driver and a bare channel, in real
//! time. A test waits for an event by polling with a generous bound and
//! checks a timing rule against the instants the fake recorded, never
//! against what a fixed sleep happened to let through, so a slow scheduler
//! or test thread cannot flip a verdict.
#![allow(clippy::assert_is_empty)]

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::{FrameDriver, run_frame_scheduler};

const WINDOW: Duration = Duration::from_millis(100);

#[derive(Clone, Debug, PartialEq)]
enum Ev {
    Feed(Vec<u8>),
    Cut,
    Flush,
}

#[derive(Clone, Default)]
struct Shared {
    log: Arc<Mutex<Vec<(Instant, Ev)>>>,
    deadline: Arc<Mutex<Option<Instant>>>,
}

impl Shared {
    fn events(&self) -> Vec<Ev> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .map(|(_, e)| e.clone())
            .collect()
    }
    fn entries(&self) -> Vec<(Instant, Ev)> {
        self.log.lock().unwrap().clone()
    }
    fn cuts(&self) -> Vec<Instant> {
        let log = self.log.lock().unwrap();
        log.iter()
            .filter(|(_, e)| *e == Ev::Cut)
            .map(|(t, _)| *t)
            .collect()
    }
    fn count(&self, ev: &Ev) -> usize {
        self.events().iter().filter(|e| *e == ev).count()
    }
}

struct Fake(Shared);

impl FrameDriver for Fake {
    fn feed(&mut self, bytes: &[u8]) {
        self.0
            .log
            .lock()
            .unwrap()
            .push((Instant::now(), Ev::Feed(bytes.to_vec())));
    }
    fn cut(&mut self) {
        self.0.log.lock().unwrap().push((Instant::now(), Ev::Cut));
    }
    fn sync_deadline(&self) -> Option<Instant> {
        *self.0.deadline.lock().unwrap()
    }
    fn flush_sync(&mut self) {
        *self.0.deadline.lock().unwrap() = None;
        self.0.log.lock().unwrap().push((Instant::now(), Ev::Flush));
    }
}

fn start() -> (mpsc::Sender<Vec<u8>>, Shared, thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let shared = Shared::default();
    let mut fake = Fake(shared.clone());
    let handle = thread::spawn(move || run_frame_scheduler(&rx, WINDOW, &mut fake));
    (tx, shared, handle)
}

fn pause(d: Duration) {
    thread::sleep(d);
}

/// Poll until `cond` holds, bounded generously so only a real hang fails.
fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
    let give_up = Instant::now() + Duration::from_secs(10);
    while !cond() {
        assert!(Instant::now() < give_up, "timed out waiting for {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn is_feed(e: &Ev) -> bool {
    matches!(e, Ev::Feed(_))
}

/// Timer and clock granularity allowed when comparing recorded instants.
const SLACK: Duration = Duration::from_millis(5);

#[test]
fn the_first_chunk_is_fed_and_cut_at_once() {
    let (tx, shared, handle) = start();
    tx.send(b"a".to_vec()).unwrap();
    wait_until("the feed and its cut", || shared.events().len() >= 2);
    assert_eq!(shared.events(), vec![Ev::Feed(b"a".to_vec()), Ev::Cut]);
    drop(tx);
    handle.join().unwrap();
    assert_eq!(shared.count(&Ev::Cut), 1, "nothing new, no final cut");
}

#[test]
fn a_burst_is_fed_chunk_by_chunk_and_its_tail_cut_once() {
    let (tx, shared, handle) = start();
    for c in [b"1", b"2", b"3", b"4"] {
        tx.send(c.to_vec()).unwrap();
        pause(WINDOW / 10);
    }
    wait_until("all four fed and the tail cut", || {
        let e = shared.events();
        e.iter().filter(|e| is_feed(e)).count() == 4 && e.last() == Some(&Ev::Cut)
    });
    let log = shared.entries();
    let feeds: Vec<_> = log.iter().filter(|(_, e)| is_feed(e)).collect();
    let fed: Vec<_> = feeds.iter().map(|(_, e)| e.clone()).collect();
    let want: Vec<_> = [b"1", b"2", b"3", b"4"]
        .iter()
        .map(|c| Ev::Feed(c.to_vec()))
        .collect();
    assert_eq!(fed, want, "every chunk fed, in order");
    // The first chunk takes the leading edge: its cut is the very next entry.
    assert_eq!(log[1].1, Ev::Cut, "{log:?}");
    let cuts = shared.cuts();
    // The tail is cut after the window, never sooner than one window later.
    for pair in cuts.windows(2) {
        assert!(pair[1].duration_since(pair[0]) + SLACK >= WINDOW);
    }
    // If the whole burst landed inside the window, only the leading cut and
    // the tail cut exist (a slow test thread may spread it over more).
    let last_feed = feeds.last().unwrap().0;
    if last_feed < cuts[0] + WINDOW {
        assert_eq!(cuts.len(), 2, "{log:?}");
    }
    drop(tx);
    handle.join().unwrap();
    assert_eq!(
        shared.count(&Ev::Cut),
        cuts.len(),
        "no final cut: not dirty"
    );
}

#[test]
fn cuts_are_never_closer_than_the_window() {
    let (tx, shared, handle) = start();
    let started = Instant::now();
    while started.elapsed() < WINDOW * 5 {
        tx.send(b"x".to_vec()).unwrap();
        pause(Duration::from_millis(5));
    }
    drop(tx);
    handle.join().unwrap();
    let cuts = shared.cuts();
    assert!(cuts.len() >= 2, "{} cuts", cuts.len());
    // At most one per window, except the final cut on disconnect.
    let timed = &cuts[..cuts.len() - 1];
    for pair in timed.windows(2) {
        let gap = pair[1].duration_since(pair[0]);
        assert!(gap + SLACK >= WINDOW, "{gap:?}");
    }
}

#[test]
fn a_sync_deadline_flushes_and_cuts_without_further_output() {
    let (tx, shared, handle) = start();
    tx.send(b"a".to_vec()).unwrap();
    wait_until("the first cut", || shared.count(&Ev::Cut) == 1);
    // An update opened by the feed; the scheduler learns of it on its next
    // loop, so wake it with a chunk, then leave it quiet.
    let deadline = Instant::now() + WINDOW * 3;
    *shared.deadline.lock().unwrap() = Some(deadline);
    tx.send(b"b".to_vec()).unwrap();
    wait_until("the flush and the cut after it", || {
        let e = shared.events();
        e.iter()
            .position(|e| *e == Ev::Flush)
            .is_some_and(|i| e.len() > i + 1)
    });
    let log = shared.entries();
    let flush = log.iter().position(|(_, e)| *e == Ev::Flush).unwrap();
    assert_eq!(shared.count(&Ev::Flush), 1, "{log:?}");
    assert!(log[flush].0 >= deadline, "not before the deadline");
    assert_eq!(log[flush + 1].1, Ev::Cut, "{log:?}");
    drop(tx);
    handle.join().unwrap();
}

#[test]
fn disconnect_makes_the_final_cut() {
    let (tx, shared, handle) = start();
    tx.send(b"a".to_vec()).unwrap();
    wait_until("the first cut", || shared.count(&Ev::Cut) == 1);
    tx.send(b"b".to_vec()).unwrap();
    wait_until("the second feed", || {
        shared.events().iter().filter(|e| is_feed(e)).count() == 2
    });
    drop(tx);
    handle.join().unwrap();
    // Whether "b" took the leading edge, was tail-cut, or was left for the
    // disconnect, it is cut exactly once, and the log ends on that cut.
    let events = shared.events();
    assert_eq!(events.last(), Some(&Ev::Cut), "{events:?}");
    assert_eq!(shared.count(&Ev::Cut), 2, "{events:?}");
    assert_eq!(events.len(), 4, "{events:?}");
}

#[test]
fn disconnect_with_an_open_sync_flushes_then_cuts() {
    let (tx, shared, handle) = start();
    *shared.deadline.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
    drop(tx);
    handle.join().unwrap();
    assert_eq!(shared.events(), vec![Ev::Flush, Ev::Cut]);
}

#[test]
fn idle_never_cuts() {
    let (tx, shared, handle) = start();
    pause(WINDOW * 3);
    assert!(shared.events().is_empty());
    drop(tx);
    handle.join().unwrap();
    assert!(shared.events().is_empty(), "nothing fed, no final cut");
}
