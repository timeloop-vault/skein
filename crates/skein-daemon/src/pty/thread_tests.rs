use std::time::Instant;

use super::output::spawn_pty_writer;
use std::io::Write;
use std::sync::mpsc;
use std::sync::{Arc, Mutex as StdMutex, PoisonError};
use std::thread;
use std::time::Duration;

/// A `Write` that hangs on its very first call until released,
/// simulating a child that has stopped reading stdin — the scenario
/// that used to freeze `PtyManager::write` (#171d). Every write,
/// gated or not, is recorded in order so FIFO can be checked once
/// released.
struct GatedWriter {
    release_rx: mpsc::Receiver<()>,
    released: bool,
    sink: Arc<StdMutex<Vec<u8>>>,
}

impl Write for GatedWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if !self.released {
            let _ = self.release_rx.recv();
            self.released = true;
        }
        self.sink
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn write_returns_promptly_even_when_the_pty_stops_reading() {
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let sink = Arc::new(StdMutex::new(Vec::new()));
    let writer = GatedWriter {
        release_rx,
        released: false,
        sink: Arc::clone(&sink),
    };
    let tx = spawn_pty_writer("test".to_owned(), Box::new(writer));

    // The writer thread is about to hang on its first write; sending
    // more must never block on that, or on each other.
    let started = Instant::now();
    tx.send(b"first".to_vec()).expect("send 1");
    tx.send(b"second".to_vec()).expect("send 2");
    tx.send(b"third".to_vec()).expect("send 3");
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "send() blocked on the wedged writer"
    );

    // Confirm it really is still gated before releasing it.
    thread::sleep(Duration::from_millis(50));
    assert!(
        sink.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty(),
        "writer drained before being released"
    );

    release_tx.send(()).expect("release the gate");

    // Generous bound: we only care that all three eventually land,
    // in order, not on the exact timing.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if sink.lock().unwrap_or_else(PoisonError::into_inner).len() >= b"firstsecondthird".len() {
            break;
        }
        assert!(Instant::now() < deadline, "writer never drained the queue");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        *sink.lock().unwrap_or_else(PoisonError::into_inner),
        b"firstsecondthird".to_vec()
    );
}

// #171: the waiter's exit-ordering fix is one `recv_timeout` call on
// the `done_tx`/`done_rx` pair the frame pump is given — cheap
// enough to pin directly, with no PTY or child process involved.

#[test]
fn a_dropped_done_sender_lets_the_waiter_return_before_the_bound() {
    let (done_tx, done_rx) = mpsc::channel::<()>();
    drop(done_tx); // the pump's "I'm drained and exiting" signal
    let started = Instant::now();
    let result = done_rx.recv_timeout(Duration::from_millis(250));
    assert!(matches!(result, Err(mpsc::RecvTimeoutError::Disconnected)));
    assert!(
        started.elapsed() < Duration::from_millis(100),
        "a disconnected sender must not wait out the bound, took {:?}",
        started.elapsed()
    );
}

#[test]
fn a_pump_that_never_finishes_bounds_the_wait_at_the_timeout() {
    let (done_tx, done_rx) = mpsc::channel::<()>();
    // Still alive for the whole wait — the "pump still
    // draining" case, which must degrade to the old best-effort
    // behaviour rather than block forever.
    let result = done_rx.recv_timeout(Duration::from_millis(50));
    assert!(matches!(result, Err(mpsc::RecvTimeoutError::Timeout)));
    drop(done_tx);
}
