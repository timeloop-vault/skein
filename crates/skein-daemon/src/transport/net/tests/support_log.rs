//! Captures tracing events in memory without a new dependency: a minimal
//! `Subscriber` (#978). Every level is enabled, so a `tracing` event in the
//! stack (hyper, rustls, ours) that printed a token would show up. Records of
//! the `log` crate (tungstenite's) are NOT captured: what keeps a token out of
//! those is skeind's log filter, tested in `skeind/src/logging/tests.rs`.

use std::fmt::Write as _;
use std::sync::{Arc, OnceLock};

use parking_lot::Mutex;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

#[derive(Clone, Default)]
pub struct Captured(Arc<Mutex<Vec<String>>>);

impl Captured {
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().clone()
    }

    /// The process-wide capture of the network stack's events, installed on
    /// first use. Global, not `set_default`: a scoped subscriber races the
    /// callsite interest cache when other tests log on other threads (a
    /// callsite then stays disabled and the line is lost). Other tests'
    /// lines land in it too, so a test matches on what is unique to it.
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<Captured> = OnceLock::new();
        GLOBAL.get_or_init(|| {
            let captured = Captured::default();
            tracing::subscriber::set_global_default(Collect(captured.clone()))
                .expect("no other global tracing subscriber in the daemon's tests");
            captured
        })
    }
}

/// Where a line is recorded: the stack under test and what it runs on.
fn wanted(target: &str) -> bool {
    [
        "skein_daemon::transport",
        "skein_daemon::devices",
        "skein_daemon::dispatch",
        "skein_daemon::client_router",
        "skein_daemon::peer_link",
        "skein_client",
        "hyper",
        "axum",
        "rustls",
        "tokio_rustls",
        "tower",
    ]
    .iter()
    .any(|p| target.starts_with(p))
}

/// The most lines kept; the oldest half goes when it is passed.
const MAX_LINES: usize = 100_000;

struct Collect(Captured);

struct Fields(String);

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let _ = write!(self.0, " {}={value:?}", field.name());
    }
}

impl Subscriber for Collect {
    fn enabled(&self, meta: &Metadata<'_>) -> bool {
        wanted(meta.target())
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields(String::new());
        event.record(&mut fields);
        let meta = event.metadata();
        let line = format!("{} {}:{}", meta.level(), meta.target(), fields.0);
        let mut lines = self.0.0.lock();
        if lines.len() >= MAX_LINES {
            lines.drain(..MAX_LINES / 2);
        }
        lines.push(line);
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
