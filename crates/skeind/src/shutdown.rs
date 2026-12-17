//! The stop sequence (#798): what runs once an OS signal or a stop request
//! arrives.
//!
//! The first step is `Daemon::announce_stopping` (`skein://daemon-stopping`).
//!
//! Two things run at the same time, and both are bounded:
//! 1. `Daemon::shutdown` on a blocking thread. Its first step is the room
//!    flush, so the data that matters is on disk before anything slow
//!    happens (Windows may end the process seconds after a console close,
//!    see `signals.rs`); then every harness tree and sidecar is stopped and
//!    the rooms are flushed again.
//! 2. The socket server: it stops accepting and gives open connections up to
//!    2 s to flush (the reply to a stop request is already queued on its
//!    connection and goes out in that window), then closes them. The network
//!    listener (#978), when there is one, is closed the same way, together.
//!
//! A second signal while this runs is ignored on every OS: `run` keeps the
//! `StopSignals` alive until it returns, and nothing polls them.

use skein_daemon::daemon::Daemon;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::net::NetServer;

/// Why the process is stopping.
pub struct Stop {
    pub reason: String,
}

/// Runs the sequence and turns its report into the exit result.
///
/// # Errors
/// A room flush failed.
pub async fn run(
    stop: Stop,
    d: Daemon,
    close_socket: oneshot::Sender<()>,
    serving: JoinHandle<()>,
    net: Option<NetServer>,
) -> Result<(), Box<dyn std::error::Error>> {
    tracing::info!(reason = %stop.reason, "skeind stopping");

    // First, and before the socket is told to close: the event is queued on
    // every subscribed connection now, so the close's flush window writes it
    // out and a client can tell this stop from a crash.
    d.announce_stopping(&stop.reason);
    let harnesses = tokio::task::spawn_blocking(move || d.shutdown());
    let _ = close_socket.send(());
    // The network listener closes at the same point, with the same bounds.
    let net_serving = net.map(NetServer::close);
    let net_served = async {
        match net_serving {
            Some(h) => h.await,
            None => Ok(()),
        }
    };
    let (report, served, net_served) = tokio::join!(harnesses, serving, net_served);

    if let Err(e) = served {
        tracing::warn!(error = %e, "the socket server ended abnormally");
    }
    if let Err(e) = net_served {
        tracing::warn!(error = %e, "the network listener ended abnormally");
    }
    let report = report.map_err(|e| format!("the shutdown thread failed: {e}"))?;
    tracing::info!(
        stopped_harnesses = report.stopped,
        flush_error = report.flush_error.as_deref().unwrap_or("none"),
        "skeind stopped"
    );
    match report.flush_error {
        Some(e) => Err(format!("flushing the rooms failed: {e}").into()),
        None => Ok(()),
    }
}
