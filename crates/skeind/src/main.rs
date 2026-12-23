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
//! start while another skeind that is serving holds it: two daemons on one
//! `skein.db` erase each other's rooms. A holder that serves nothing (one that
//! is stopping) is waited for, up to 20 s (#1090).

mod args;
mod build;
mod cli;
mod lock_wait;
mod logging;
mod net;
mod run;
mod seams;
mod shutdown;
mod signals;
mod update;

use std::io::Write;
use std::process::ExitCode;

use args::{Command, USAGE};

/// Unix: leaves the launcher's session and controlling terminal (#894), so a
/// closing terminal's SIGHUP never reaches the daemon. Returns the failure to
/// report, if any; it never stops the start. `setsid` fails with EPERM when
/// the process already leads a process group (started from a shell, say);
/// that is expected and harmless, so it is not reported. Any other error is.
#[cfg(unix)]
fn detach_session() -> Option<rustix::io::Errno> {
    rustix::process::setsid()
        .err()
        .filter(|e| *e != rustix::io::Errno::PERM)
}

/// Writes a line to stderr and ignores a failure. The app may exit while
/// skeind keeps running (#895), which closes the pipe: `eprintln!` would
/// panic on that, and a daemon must not die of a message nobody reads.
fn say_err(line: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

/// The same for stdout.
fn say_out(line: std::fmt::Arguments<'_>) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

fn main() -> ExitCode {
    #[cfg(unix)]
    if let Some(e) = detach_session() {
        say_err(format_args!(
            "skeind: warning: cannot start a new session: {e}"
        ));
    }
    match args::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            say_out(format_args!("{USAGE}"));
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            say_out(format_args!("skeind {}", build::VERSION));
            ExitCode::SUCCESS
        }
        Err(e) => {
            say_err(format_args!("skeind: {e}\n\n{USAGE}"));
            ExitCode::from(2)
        }
        Ok(Command::Cli(inv)) => {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    say_err(format_args!("skeind: cannot start the runtime: {e}"));
                    return ExitCode::FAILURE;
                }
            };
            let result = rt.block_on(cli::run(inv));
            if let Err(e) = &result {
                say_err(format_args!("skeind: {}", e.message()));
            }
            ExitCode::from(cli::exit_status(&result))
        }
        Ok(Command::Run(a)) => {
            let rt = match tokio::runtime::Runtime::new() {
                Ok(rt) => rt,
                Err(e) => {
                    say_err(format_args!("skeind: cannot start the runtime: {e}"));
                    return ExitCode::FAILURE;
                }
            };
            match rt.block_on(run::run(a)) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    say_err(format_args!("skeind: {e}"));
                    ExitCode::FAILURE
                }
            }
        }
    }
}
