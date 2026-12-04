//! `skeind`: the Skein daemon as its own process (#795). A thin `main` that
//! builds the daemon and serves it on the local socket; the event stream and
//! daemon-to-client requests come in #796 and #797, stopping and logging in
//! #798.
//!
//! SAFETY OF THE DATA: there is no lock file until #798. Never point
//! `--data-dir` at a profile that a running Skein app (or another skeind with
//! a different identifier) is using: two daemons on one `skein.db` erase each
//! other's rooms.

mod args;
mod run;
mod seams;

use std::process::ExitCode;

use args::{Command, USAGE};

fn main() -> ExitCode {
    match args::parse(std::env::args().skip(1)) {
        Ok(Command::Help) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("skeind {}", env!("CARGO_PKG_VERSION"));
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
