//! Tracing setup: a daily-rotating file log plus stderr.
//!
//! Stderr is best effort: a closed pipe is ignored, never an error (#908).

use skein_daemon::log_filter::may_log;
use tauri::Manager;
use tracing::Subscriber;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::filter_fn;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::fmt::writer::MakeWriterExt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

#[cfg(test)]
mod tests;

/// Hold the non-blocking tracing-appender guard for the lifetime of
/// the app. Dropping it stops the background flush thread; pending
/// log lines from just-before-quit can be lost. Kept in Tauri state
/// so it lives until process exit. The guard's value is never read —
/// only its `Drop` matters.
#[allow(dead_code)]
struct LogGuard(tracing_appender::non_blocking::WorkerGuard);

pub(super) fn init(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    // Daily-rotating file log in the OS-conventional app log dir,
    // plus stderr (visible when launched from a terminal). The
    // bundled .app on macOS doesn't surface stderr anywhere
    // user-visible, so the file is what release-build debugging
    // actually relies on.
    //
    // macOS:   ~/Library/Logs/com.timeloop-vault.skein/skein.log.YYYY-MM-DD
    // Linux:   ~/.local/state/com.timeloop-vault.skein/logs/...
    // Windows: %LOCALAPPDATA%\com.timeloop-vault.skein\logs\...
    //
    // RUST_LOG env var overrides the default `info` level for
    // anyone debugging a particular subsystem (e.g.
    // `RUST_LOG=skein_app::pty=debug`).
    let log_dir = app.path().app_log_dir()?;
    std::fs::create_dir_all(&log_dir)?;
    let appender = tracing_appender::rolling::daily(&log_dir, "skein.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(appender);
    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    // Also forwards `log` records.
    subscriber(env_filter, (|| QuietStderr).and(non_blocking)).init();
    app.manage(LogGuard(guard));
    let identifier = &app.config().identifier;
    tracing::info!(
        version = crate::build_info::VERSION,
        profile = crate::build_info::profile_for_identifier(identifier),
        commit = crate::build_info::commit().unwrap_or("unknown"),
        log_dir = %log_dir.display(),
        "Skein starting"
    );
    Ok(())
}

fn subscriber<W>(filter: EnvFilter, writer: W) -> impl Subscriber + Send + Sync
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        // Its only report is `eprintln!`, which panics on a dead stderr (#908).
        .log_internal_errors(false)
        .finish()
        // A layer of its own: no `RUST_LOG` directive can override it. It
        // keeps a remote host's device token out of the log (#1109).
        .with(filter_fn(may_log))
}

/// Stderr that never fails: a closed pipe must not take a log call down.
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
