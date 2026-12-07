//! `skeind`: the Skein daemon as its own process (#795). A thin `main` that
//! builds the daemon and serves it on the local socket until it is asked to
//! stop (#798): an OS signal (SIGTERM/SIGINT/SIGHUP, or the Windows console
//! events) or a stop request over the socket. It then stops its harnesses,
//! flushes the rooms and exits 0 (non-zero when the flush failed). It logs to
//! `<log-dir>/skeind.log.YYYY-MM-DD` and stderr, and runs with or without a
//! client: the open rooms' harnesses start at daemon start.
//!
//! SAFETY OF THE DATA: the daemon takes an exclusive lock on
//! `<data-dir>/skeind.lock` before it opens anything (#798), and refuses to
//! start when a running Skein app or another skeind holds it: two daemons on
//! one `skein.db` erase each other's rooms.

mod args;
mod build;
mod logging;
mod run;
mod seams;
mod shutdown;
mod signals;

use std::process::ExitCode;

use args::{Command, USAGE};

/// Unix: leaves the launcher's session and controlling terminal (#894), so a
/// closing terminal's SIGHUP never reaches the daemon. Returns the failure to
/// report, if any; it never stops the start. `setsid` fails with EPERM when
/// the process already leads a process group (started from a shell, say),
/// which is harmless: nothing to detach from then.
#[cfg(unix)]
fn detach_session() -> Option<rustix::io::Errno> {
    rustix::process::setsid().err()
}

fn main() -> ExitCode {
    #[cfg(unix)]
    if let Some(e) = detach_session() {
        eprintln!("skeind: warning: cannot start a new session: {e}");
    }
    match args::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("skeind {}", build::VERSION);
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("skeind: {e}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Ok(Command::Run(a)) => {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    eprintln!("skeind: cannot start the runtime: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match rt.block_on(run::run(a)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("skeind: {e}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}
