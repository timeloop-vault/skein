//! Closing the socket server (#798): the signal every connection watches and
//! the bounds on how long a close may take.

use std::time::Duration;

use tokio::sync::watch;
use tokio::task::JoinHandle;

/// The whole budget for closing the server's connections once shutdown is
/// asked for: in-flight requests finishing and queues flushing. Short because
/// Windows gives a console-close handler about 5 s in total, and the daemon
/// has more to do than this.
pub(super) const SHUTDOWN_FLUSH_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a connection's writer gets, after its queue is finished, to write
/// what is left and shut its half down. A client that stopped reading must
/// not pin the writer task. Ordinary mid-stream writes have no timeout: the
/// stream backlog cap and the permits bound those.
pub(super) const WRITER_CLOSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Tells every connection of a server that it must close. Once fired it
/// stays fired, so a connection that starts late sees it at once.
pub(super) struct CloseSignal(watch::Sender<bool>);

impl CloseSignal {
    pub(super) fn new() -> Self {
        Self(watch::channel(false).0)
    }

    pub(super) fn fire(&self) {
        self.0.send_replace(true);
    }

    /// Resolves once the server is closing.
    pub(super) async fn wait(&self) {
        let _ = self.0.subscribe().wait_for(|closing| *closing).await;
    }

    /// Resolves after `normal`, or [`SHUTDOWN_FLUSH_TIMEOUT`] after the
    /// server started closing, whichever is first.
    pub(super) async fn limit(&self, normal: Duration) {
        tokio::select! {
            () = tokio::time::sleep(normal) => {}
            () = async {
                self.wait().await;
                tokio::time::sleep(SHUTDOWN_FLUSH_TIMEOUT).await;
            } => {}
        }
    }
}

/// Waits for a writer whose queue was finished to write its rest and shut
/// down, within [`WRITER_CLOSE_TIMEOUT`] (and the shutdown deadline); aborts
/// it when that runs out.
pub(super) async fn await_writer(task: &mut JoinHandle<()>, close: &CloseSignal) {
    tokio::select! {
        _ = &mut *task => {}
        () = close.limit(WRITER_CLOSE_TIMEOUT) => {
            tracing::debug!("socket writer did not finish in time, aborting it");
            task.abort();
        }
    }
}
