//! What the app learns about a helper it started detached (#895): the tail of
//! its stderr and how it ended. Without it, a skeind that refuses at once
//! (instance lock held, bad args) is only ever "did not start".

use std::io::Read;
use std::process::{Child, ChildStderr};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

/// How much of the child's stderr is kept (the last bytes).
const TAIL_BYTES: usize = 4096;
/// The longest one-line description [`ChildWatch::describe`] returns.
const DESCRIBE_CHARS: usize = 300;
/// How long the reaper waits for the stderr drain to finish before recording
/// the exit, so the last bytes land first.
const DRAIN_GRACE: Duration = Duration::from_millis(200);

/// The last [`TAIL_BYTES`] of a byte stream.
#[derive(Debug, Default)]
struct TailRing {
    bytes: Vec<u8>,
    /// Set once bytes were dropped: the first line is then likely partial.
    wrapped: bool,
}

impl TailRing {
    fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
        let over = self.bytes.len().saturating_sub(TAIL_BYTES);
        if over > 0 {
            self.wrapped = true;
            self.bytes.drain(..over);
        }
    }

    /// The tail as one trimmed line: lines joined with a space. Once the ring
    /// has wrapped, the partial first line and the replacement characters a
    /// cut multi-byte sequence decodes to are dropped.
    fn one_line(&self) -> String {
        let text = String::from_utf8_lossy(&self.bytes);
        let mut text: &str = &text;
        if self.wrapped {
            if let Some(nl) = text.find('\n') {
                text = &text[nl + 1..];
            }
            text = text.trim_start_matches('\u{FFFD}');
        }
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    }
}

#[derive(Debug, Default)]
struct Shared {
    tail: TailRing,
    /// `Some` once the process ended: "exited with code 1".
    exit: Option<String>,
}

/// A cloneable view of one started process. A default one watches nothing and
/// reports "still running" forever (what tests' fake launchers return).
#[derive(Debug, Clone, Default)]
pub(crate) struct ChildWatch(Arc<Mutex<Shared>>);

impl ChildWatch {
    /// Appends stderr bytes (the drain thread's, or a test's).
    pub fn push_stderr(&self, chunk: &[u8]) {
        self.0.lock().tail.push(chunk);
    }

    /// Records how the process ended.
    pub fn set_exit(&self, description: String) {
        self.0.lock().exit = Some(description);
    }

    /// Whether the process has ended.
    pub fn has_exited(&self) -> bool {
        self.0.lock().exit.is_some()
    }

    /// One line, at most [`DESCRIBE_CHARS`] characters: how it ended, whole,
    /// then the end of what it wrote in the remaining budget. A running
    /// process reads "still running".
    pub fn describe(&self) -> String {
        let shared = self.0.lock();
        let head = shared.exit.as_deref().unwrap_or("still running");
        let line = shared.tail.one_line();
        let budget = DESCRIBE_CHARS.saturating_sub(head.chars().count() + 2);
        if line.is_empty() || budget < 2 {
            return head.to_owned();
        }
        let count = line.chars().count();
        if count <= budget {
            return format!("{head}: {line}");
        }
        let tail: String = line.chars().skip(count - (budget - 1)).collect();
        format!("{head}: …{tail}")
    }
}

/// Drains `stderr` until it closes, and records the exit when `child` ends.
/// Two threads: the pipe must always be drained (skeind's tracing writes to
/// stderr for its whole life), and the waiter doubles as the Unix reaper.
pub(super) fn watch(mut child: Child) -> ChildWatch {
    let watch = ChildWatch::default();
    // The sender drops when the drain ends (EOF, error, or no thread), which
    // wakes the reaper. Its wait is bounded: a grandchild holding the pipe
    // would keep the drain alive forever.
    let (drained_tx, drained_rx) = std::sync::mpsc::channel::<()>();
    if let Some(stderr) = child.stderr.take() {
        let sink = watch.clone();
        // Unspawnable thread: the pipe is then never read; the child would
        // block on a full pipe, so drop our end (it then gets EPIPE, which
        // skeind ignores) by letting `stderr` drop with the closure.
        let _ = std::thread::Builder::new()
            .name("skein-helper-stderr".to_owned())
            .spawn(move || {
                let _signal = drained_tx;
                drain(stderr, &sink);
            });
    }
    let sink = watch.clone();
    let _ = std::thread::Builder::new()
        .name("skein-helper-reaper".to_owned())
        .spawn(move || {
            let description = match child.wait() {
                Ok(status) => match status.code() {
                    Some(code) => format!("exited with code {code}"),
                    None => format!("ended ({status})"),
                },
                Err(e) => format!("could not be waited on ({e})"),
            };
            let _ = drained_rx.recv_timeout(DRAIN_GRACE);
            sink.set_exit(description);
        });
    watch
}

fn drain(mut stderr: ChildStderr, sink: &ChildWatch) {
    let mut buf = [0_u8; 1024];
    loop {
        match stderr.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => sink.push_stderr(&buf[..n]),
        }
    }
}

#[cfg(test)]
mod tests;
