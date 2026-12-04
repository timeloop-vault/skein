//! `skein-tray`: the Skein tray-icon helper as its own process (#799). A thin
//! `main`: parse the launch arguments, log to `<log-dir>/skein-tray.log.*` and
//! stderr, then run the tray shell until the daemon's socket closes (exit 0)
//! or the daemon cannot be reached (exit 1). A bad command line exits 2.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod shell;

use std::process::ExitCode;

use skein_proto::wire::Endpoint;
use skein_tray::{args, logging};

fn main() -> ExitCode {
    let a = match args::parse(std::env::args().skip(1)) {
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
    let endpoint = Endpoint::for_profile(&a.identifier, &a.data_dir);
    ExitCode::from(shell::run(&a, endpoint))
}
