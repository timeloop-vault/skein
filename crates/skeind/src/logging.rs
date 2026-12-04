//! Tracing setup: a daily-rotating file log plus stderr (#798), modelled on
//! the app's `setup/logging.rs`.
//!
//! The file is `skeind.log.YYYY-MM-DD`, deliberately not the app's
//! `skein.log.*`: neither process holds a file the other rotates.

use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::fmt::writer::MakeWriterExt;

/// Creates `log_dir` and starts logging to it and to stderr. `RUST_LOG`
/// overrides the default `info` filter. Keep the guard alive until the very
/// end of the process: dropping it flushes the last lines.
///
/// # Errors
/// The directory cannot be created or a subscriber is already installed.
pub fn init(log_dir: &Path) -> Result<WorkerGuard, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(log_dir)?;
    let appender = tracing_appender::rolling::daily(log_dir, "skeind.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(appender);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(std::io::stderr.and(non_blocking))
        .try_init()
        .map_err(|e| e.to_string())?;
    Ok(guard)
}
