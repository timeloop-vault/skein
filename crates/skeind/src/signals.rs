//! The OS asking the process to end (#798).
//!
//! Unix: SIGTERM (a service manager or `kill`), SIGINT (Ctrl+C) and SIGHUP
//! (the terminal went away).
//!
//! Windows: Ctrl+C and Ctrl+Break are ordinary console events. The other
//! three, `ctrl_close` (the console window is closed), `ctrl_logoff` and
//! `ctrl_shutdown`, are different: tokio documents that Windows gives the
//! process only a short grace period to handle them (about 5 seconds for a
//! console close) and then ends it, whatever the handler is still doing. That
//! is why the shutdown sequence flushes the rooms first and bounds every
//! later step: the data that matters is written before the process can be
//! cut off, and a slow harness teardown cannot hold a close hostage.

/// The installed handlers. Create it as early as possible, so a signal during
/// startup is queued for [`recv`](Self::recv) instead of ending the process,
/// and keep it alive until `run` returns: while it exists a second signal
/// during the shutdown is swallowed on every OS (on Windows tokio's console
/// handler reports "not handled", and so ends the process, once no receiver
/// is alive).
#[cfg(unix)]
pub struct StopSignals {
    term: tokio::signal::unix::Signal,
    int: tokio::signal::unix::Signal,
    hup: tokio::signal::unix::Signal,
}

#[cfg(unix)]
impl StopSignals {
    /// # Errors
    /// A signal handler could not be installed.
    pub fn new() -> std::io::Result<Self> {
        use tokio::signal::unix::{SignalKind, signal};
        Ok(Self {
            term: signal(SignalKind::terminate())?,
            int: signal(SignalKind::interrupt())?,
            hup: signal(SignalKind::hangup())?,
        })
    }

    /// Resolves with a short reason once the OS asks the process to end.
    pub async fn recv(&mut self) -> &'static str {
        tokio::select! {
            _ = self.term.recv() => "SIGTERM",
            _ = self.int.recv() => "SIGINT",
            _ = self.hup.recv() => "SIGHUP",
        }
    }
}

/// See the unix variant.
#[cfg(windows)]
pub struct StopSignals {
    c: tokio::signal::windows::CtrlC,
    brk: tokio::signal::windows::CtrlBreak,
    close: tokio::signal::windows::CtrlClose,
    shutdown: tokio::signal::windows::CtrlShutdown,
    logoff: tokio::signal::windows::CtrlLogoff,
}

#[cfg(windows)]
impl StopSignals {
    /// # Errors
    /// A signal handler could not be installed.
    pub fn new() -> std::io::Result<Self> {
        use tokio::signal::windows::{ctrl_break, ctrl_c, ctrl_close, ctrl_logoff, ctrl_shutdown};
        Ok(Self {
            c: ctrl_c()?,
            brk: ctrl_break()?,
            close: ctrl_close()?,
            shutdown: ctrl_shutdown()?,
            logoff: ctrl_logoff()?,
        })
    }

    /// Resolves with a short reason once the OS asks the process to end.
    pub async fn recv(&mut self) -> &'static str {
        tokio::select! {
            _ = self.c.recv() => "ctrl-c",
            _ = self.brk.recv() => "ctrl-break",
            _ = self.close.recv() => "console close",
            _ = self.shutdown.recv() => "system shutdown",
            _ = self.logoff.recv() => "logoff",
        }
    }
}
