//! `skein-tray`: the Skein tray-icon helper as its own process (#799). A thin
//! `main`: parse the launch arguments, log to `<log-dir>/skein-tray.log.*` and
//! stderr, then run the tray shell until the daemon's socket closes (exit 0)
//! or the daemon cannot be reached (exit 1). A bad command line exits 2. One
//! helper runs per data dir: a duplicate logs one line and exits 0.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod shell;

use std::process::ExitCode;

use skein_proto::wire::Endpoint;
use skein_tray::{args, instance_lock, logging};

/// Unix: leaves the launcher's session and controlling terminal (#894), so a
/// closing terminal's SIGHUP never reaches the helper. Returns the failure to
/// report, if any; it never stops the start. `setsid` fails with EPERM when
/// the process already leads a process group (started from a shell, say);
/// that is expected and harmless, so it is not reported. Any other error is.
#[cfg(unix)]
fn detach_session() -> Option<rustix::io::Errno> {
    rustix::process::setsid()
        .err()
        .filter(|e| *e != rustix::io::Errno::PERM)
}

fn main() -> ExitCode {
    #[cfg(unix)]
    let detach_failure = detach_session();
    let a = match args::parse(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("skein-tray: {e}");
            return ExitCode::from(2);
        }
    };
    let _guard = match logging::init(&a.log_dir) {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("skein-tray: cannot start logging: {e}");
            return ExitCode::FAILURE;
        }
    };
    #[cfg(unix)]
    if let Some(e) = detach_failure {
        tracing::warn!(error = %e, "cannot start a new session");
    }
    // Held for the life of the process. A duplicate is the normal case (the
    // app starts the helper on every launch), so it leaves quietly with 0 -
    // after a brief retry, since a restarting daemon's old helper may still be
    // letting go of the lock.
    let _lock = match instance_lock::acquire_with_retry(&a.data_dir) {
        Ok(lock) => Some(lock),
        Err(instance_lock::LockError::Held) => {
            tracing::info!("another tray helper is already running; exiting");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            tracing::warn!(error = %e, "tray lock unavailable; continuing without the guard");
            None
        }
    };
    let endpoint = Endpoint::for_profile(&a.identifier, &a.data_dir);
    ExitCode::from(shell::run(&a, endpoint))
}
