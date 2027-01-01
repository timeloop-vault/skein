//! How a PTY's output reaches its viewers (#760, T-3): a [`FrameHub`] fed by
//! the frame scheduler. [`PtyOutput`] is what a live `Pty` holds;
//! `PtyManager` calls only its methods.

use std::io::Read;
use std::sync::{Arc, Weak, mpsc};
use std::thread;

use parking_lot::Mutex;
use portable_pty::{MasterPty, PtySize};

use super::PtyEvent;
use super::attach::{AttachOutcome, ExitRecord};
use super::engine::Modes;
use super::frames::{FrameHub, HubDriver, HubIo, run_frame_scheduler};
use super::observer::PtyObserver;
use super::output::COALESCE_WINDOW;
use crate::stream_sink::StreamSink;

/// The PTY's master, shared so the frames hub can resize it from its own lock.
pub(super) type SharedMaster = Arc<Mutex<Box<dyn MasterPty + Send>>>;

/// Resize the PTY behind `master`.
pub(super) fn resize_master(master: &SharedMaster, rows: u16, cols: u16) -> Result<(), String> {
    master
        .lock()
        .resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        })
        .map_err(|e| e.to_string())
}

/// Where one PTY's output goes: its [`FrameHub`], one engine and N viewers.
#[derive(Clone)]
pub(super) struct PtyOutput(Arc<FrameHub>);

/// What [`PtyOutput::build`] needs from the spawn.
pub(super) struct OutputInit {
    pub rows: u16,
    pub cols: u16,
    pub sink: Option<Box<dyn StreamSink<PtyEvent>>>,
    pub observer: Option<Arc<dyn PtyObserver>>,
    pub injected: bool,
    pub writer_tx: mpsc::Sender<Vec<u8>>,
    pub master: SharedMaster,
}

impl PtyOutput {
    /// Build the hub, attach the first sink and tell the observer the child
    /// exists. Runs before any thread can produce output.
    pub fn build(init: OutputInit) -> Self {
        let OutputInit {
            rows,
            cols,
            sink,
            observer,
            injected,
            writer_tx,
            master,
        } = init;
        // Weak: the `Pty` entry must hold the only strong reference, or
        // `kill` would not close the master and the reader (and so the
        // scheduler thread and the hub) would never see EOF.
        let master = Arc::downgrade(&master);
        let io = HubIo {
            reply: Box::new(move |bytes| {
                let _ = writer_tx.send(bytes);
            }),
            resize_pty: Box::new(move |r, c| {
                let master = Weak::upgrade(&master).ok_or("pty is gone")?;
                resize_master(&master, r, c)
            }),
        };
        let mut hub = FrameHub::new(rows, cols, io);
        if let Some(observer) = observer {
            observer.started(injected);
            hub = hub.with_observer(observer);
        }
        if let Some(sink) = sink {
            hub.attach(sink, Some((rows, cols)));
        }
        Self(Arc::new(hub))
    }

    /// Test hook: a weak handle on the frames hub.
    #[cfg(test)]
    pub fn hub_weak(&self) -> Weak<FrameHub> {
        Arc::downgrade(&self.0)
    }

    /// The engine's screen rows.
    pub fn screen_text(&self) -> Vec<String> {
        self.0.screen_text()
    }

    /// The engine's modes.
    pub fn modes(&self) -> Modes {
        self.0.modes()
    }

    pub fn exited(&self) -> Option<ExitRecord> {
        self.0.exited()
    }

    pub fn exit(&self, code: Option<u32>) {
        self.0.exit(code);
    }

    /// Add a viewer; `size` is its widget's size.
    pub fn attach(
        &self,
        sink: Box<dyn StreamSink<PtyEvent>>,
        size: Option<(u16, u16)>,
    ) -> (AttachOutcome, u64) {
        self.0.attach(sink, size)
    }

    pub fn detach_if(&self, attach_id: u64) -> bool {
        self.0.detach_if(attach_id)
    }

    pub fn detach(&self) -> bool {
        self.0.detach_all()
    }

    pub fn attach_id(&self) -> Option<u64> {
        self.0.latest_viewer()
    }

    /// How many live viewers the frame hub holds.
    pub fn viewer_count(&self) -> usize {
        self.0.viewer_count()
    }

    /// Append a pane notice (#809): queued until the child exits, or taken
    /// at once when it already has.
    pub fn append_notice(&self, bytes: &[u8]) {
        self.0.append_notice(bytes);
    }

    /// A viewer's input; the hub decides whether it moves the size owner.
    pub fn input(&self, viewer: u64, data: &[u8]) {
        self.0.input(viewer, data);
    }

    /// The grid, when `viewer` owns the size (#842).
    pub fn owner_grid(&self, viewer: u64) -> Option<(u16, u16)> {
        self.0.owner_grid(viewer)
    }

    /// A viewer's size report; whether the PTY itself was resized.
    pub fn resize(&self, viewer: Option<u64>, rows: u16, cols: u16) -> bool {
        self.0.resize(viewer, rows, cols)
    }

    pub fn request_redraw(&self, viewer: u64) -> bool {
        self.0.request_redraw(viewer)
    }
}

/// The reader thread (#171b): moves bytes off the PTY as fast as the OS
/// delivers them and never calls a sink itself.
pub(super) fn spawn_reader(
    id: String,
    mut reader: Box<dyn Read + Send>,
    raw_tx: mpsc::Sender<Vec<u8>>,
) {
    thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if raw_tx.send(buf[..n].to_vec()).is_err() {
                        // Scheduler already gone; nothing more to do.
                        break;
                    }
                }
            }
        }
        // Dropping `raw_tx` here is the EOF signal the scheduler
        // acts on to flush and exit.
        tracing::info!(id = %id, "pty reader exit");
    });
}

/// The thread that turns raw chunks into frames: the frame scheduler.
/// `done_tx` is dropped when it has flushed everything and is about to exit,
/// which the waiter hears.
pub(super) fn spawn_pump(
    id: String,
    raw_rx: mpsc::Receiver<Vec<u8>>,
    out: &PtyOutput,
    done_tx: mpsc::Sender<()>,
) {
    let hub = Arc::clone(&out.0);
    thread::spawn(move || {
        // Dropped after the scheduler's final cut.
        let _done_tx = done_tx;
        run_frame_scheduler(&raw_rx, COALESCE_WINDOW, &mut HubDriver::new(hub));
        tracing::info!(id = %id, "pty frame scheduler exit");
    });
}
