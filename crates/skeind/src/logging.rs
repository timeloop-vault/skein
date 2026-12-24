//! Tracing setup: a daily-rotating file log plus stderr (#798), modelled on
//! the app's `setup/logging.rs`.
//!
//! The file is `skeind.log.YYYY-MM-DD`, deliberately not the app's
//! `skein.log.*`: neither process holds a file the other rotates.
//!
//! Stderr is best effort: a closed pipe is ignored, never an error (#908).

use std::path::Path;

use skein_daemon::log_filter::may_log;
use tracing::Subscriber;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[cfg(test)]
mod tests;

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
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    subscriber(filter, (|| QuietStderr).and(non_blocking))
        // Also forwards `log` records.
        .try_init()
        .map_err(|e| e.to_string())?;
    Ok(guard)
}

fn subscriber<W>(filter: EnvFilter, writer: W) -> impl Subscriber + Send + Sync
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        // Its only report is `eprintln!`, which panics on a dead stderr (#908).
        .log_internal_errors(false)
        .finish()
        // A layer of its own: no `RUST_LOG` directive can override it.
        .with(filter_fn(may_log))
}

/// Stderr that never fails: the app pipes it and the read end closes when the
/// app quits, and a failing write must not take a log call (or a stop) down.
struct QuietStderr;

impl std::io::Write for QuietStderr {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        Ok(())
    }
}
