//! The PTY stdin plumbing: the writer thread (see the module doc in
//! `super`) and the window the frame scheduler batches output by.

use std::io::Write;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// The frame scheduler's window: at most one frame is cut per window during a
/// burst, and a chunk arriving after at least this much quiet is cut at once,
/// so typed-character echo isn't delayed. One frame at 60 Hz is a reasonable
/// amateur's proxy for "still feels live".
pub(super) const COALESCE_WINDOW: Duration = Duration::from_millis(16);

/// Spin up the dedicated writer thread for one PTY (#171d). It owns
/// `writer` and drains `Vec<u8>` messages sent on the returned channel,
/// doing the blocking `write_all` + `flush` itself.
///
/// This is what keeps `PtyManager::write` from ever touching the PTY's
/// own I/O: previously the write happened under the manager-wide lock,
/// so a child that stopped reading stdin (a full tty input queue) froze
/// that write forever — and with it `resize`/`kill`/`spawn` for every
/// *other* PTY, since they all share the same lock.
///
/// FIFO by construction: `mpsc::channel` preserves send order and the
/// loop drains one message at a time. The thread ends when the sender
/// is dropped (kill/remove) or a write errors — nothing joins it, so a
/// wedged child can never make `kill` block.
pub(super) fn spawn_pty_writer(
    id: String,
    mut writer: Box<dyn Write + Send>,
) -> mpsc::Sender<Vec<u8>> {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        while let Ok(data) = rx.recv() {
            if let Err(e) = writer.write_all(&data).and_then(|()| writer.flush()) {
                tracing::warn!(id = %id, error = %e, "pty writer error, stopping");
                break;
            }
        }
        tracing::info!(id = %id, "pty writer exit");
    });
    tx
}
