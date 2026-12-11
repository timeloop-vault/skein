//! The stream forwarders that belong to the webview's current page (#902).
//!
//! A forwarder (`forward.rs`) ends only when the daemon ends its stream, an
//! item fails to decode, or the sink errors. Tauri's `Channel::send` keeps
//! returning `Ok` after the page that made the channel is gone (it evals into
//! the new page, where the callback id is unknown), so without help every
//! forwarder of a reloaded page would run on until the socket closed. This
//! registry holds one abort handle per forwarder so the page's own boot call
//! (`page_streams_reset`) can end them. The trigger is that call, not
//! Tauri's page-load event: wry raises it from the native commit callbacks
//! with no frame filter, so a navigating child iframe (the design pane) might
//! fire it and close every live terminal stream. Aborting drops the pump
//! future and with it the `StreamReceiver`, whose guard sends `StreamClose`;
//! nothing in that drop awaits.
//!
//! Each forwarder is tagged with the generation of the page that opened it
//! (#933). The page asks for its generation at boot (`page_streams_reset`
//! bumps it and returns it) and passes it to every stream command as
//! `pageGen`. A reset closes every forwarder older than the new generation,
//! and a forwarder that registers AFTER the reset but carries an older
//! generation (an old page's async command, first polled late) is closed on
//! registration. Stamping at poll time on the Rust side could not tell these
//! apart, which is why the page supplies it.
//!
//! No Tauri types here, so it is testable on its own. One `Arc` lives for the
//! whole app and is handed to every `SocketLink`, because the link is
//! replaced on reconnect and the page outlives it.

use parking_lot::Mutex;
use tokio::task::AbortHandle;

tokio::task_local! {
    /// The page generation of the stream command being served (#933). Set by
    /// [`with_page_gen`] and read by `SocketLink::request`, which calls
    /// into it synchronously in the first poll, so it is in scope there.
    pub(crate) static PAGE_GEN: u64;
}

/// The page generation the current stream command was given, if any.
pub(crate) fn current_page_gen() -> Option<u64> {
    PAGE_GEN.try_with(|g| *g).ok()
}

/// Run `fut` with `page_gen` in scope for [`current_page_gen`], or plainly
/// when the caller gave no generation.
pub(crate) async fn with_page_gen<F: Future>(page_gen: Option<u64>, fut: F) -> F::Output {
    match page_gen {
        Some(g) => PAGE_GEN.scope(g, fut).await,
        None => fut.await,
    }
}

/// The generation counter and the running forwarders, tagged with the
/// generation that opened them. One lock, so a register and a reset are
/// atomic with each other.
#[derive(Default)]
struct Inner {
    generation: u64,
    running: Vec<(u64, AbortHandle)>,
}

/// The running forwarders, in spawn order.
#[derive(Default)]
pub(crate) struct PageStreams {
    inner: Mutex<Inner>,
}

impl PageStreams {
    /// The current page generation: 0 until the first reset.
    pub(crate) fn generation(&self) -> u64 {
        self.inner.lock().generation
    }

    /// Records a forwarder opened by page generation `page`. A forwarder from
    /// an older page than the current one is aborted at once; `None` (no page
    /// supplied one) and a generation from the future count as the current.
    /// Finished ones are dropped first, so the list stays about as long as the
    /// number of live streams over a long session.
    pub(crate) fn register(&self, handle: &AbortHandle, page: Option<u64>) {
        let stale = {
            let mut inner = self.inner.lock();
            let current = inner.generation;
            match page {
                Some(g) if g < current => true,
                other => {
                    let tag = other.map_or(current, |g| g.min(current));
                    inner.running.retain(|(_, h)| !h.is_finished());
                    inner.running.push((tag, handle.clone()));
                    false
                }
            }
        };
        if stale {
            // Abort outside the lock: a dropped receiver takes the client's own lock.
            tracing::debug!("a stream from an older page closed on registration");
            handle.abort();
        }
    }

    /// Starts a new page generation: aborts every forwarder older than it and
    /// forgets them. Returns how many were still running (for the log) and
    /// the new generation.
    pub(crate) fn reset(&self) -> (usize, u64) {
        let (old, generation) = {
            let mut inner = self.inner.lock();
            inner.generation += 1;
            let generation = inner.generation;
            let all = std::mem::take(&mut inner.running);
            let (old, keep): (Vec<_>, Vec<_>) = all.into_iter().partition(|(g, _)| *g < generation);
            inner.running = keep;
            (old, generation)
        };
        // Abort outside the lock: a dropped receiver takes the client's own lock.
        let closed = old
            .iter()
            .filter(|(_, h)| !h.is_finished())
            .map(|(_, h)| h.abort())
            .count();
        (closed, generation)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::PageStreams;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::task::JoinHandle;

    /// Sets its flag when dropped, like a stream receiver closing its stream.
    struct DropFlag(Arc<AtomicBool>);

    impl Drop for DropFlag {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// A task that owns a guard and never finishes by itself, registered
    /// with the page generation `page`.
    pub(crate) fn pending_task_for(
        streams: &PageStreams,
        page: Option<u64>,
    ) -> (JoinHandle<()>, Arc<AtomicBool>) {
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = DropFlag(Arc::clone(&dropped));
        let task = tokio::spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        });
        streams.register(&task.abort_handle(), page);
        (task, dropped)
    }

    /// As [`pending_task_for`], with no page generation.
    pub(crate) fn pending_task(streams: &PageStreams) -> (JoinHandle<()>, Arc<AtomicBool>) {
        pending_task_for(streams, None)
    }

    #[tokio::test]
    async fn reset_aborts_every_older_task_and_drops_what_it_owns() {
        let streams = PageStreams::default();
        let tasks: Vec<_> = (0..3).map(|_| pending_task(&streams)).collect();

        assert_eq!(streams.reset(), (3, 1));
        assert_eq!(streams.generation(), 1);

        for (task, dropped) in tasks {
            let err = task.await.expect_err("the task was aborted");
            assert!(err.is_cancelled());
            assert!(
                dropped.load(Ordering::SeqCst),
                "the task's guard was dropped"
            );
        }
    }

    #[tokio::test]
    async fn a_second_reset_closes_nothing_and_bumps_the_generation() {
        let streams = PageStreams::default();
        let (task, _dropped) = pending_task(&streams);

        assert_eq!(streams.reset(), (1, 1));
        assert_eq!(streams.reset(), (0, 2));
        assert!(task.await.expect_err("aborted").is_cancelled());
    }

    #[tokio::test]
    async fn a_current_generation_task_survives_the_reset_that_created_it() {
        let streams = PageStreams::default();
        let (old, _old_dropped) = pending_task_for(&streams, Some(0));
        let (_, generation) = streams.reset();
        assert!(old.await.expect_err("aborted").is_cancelled());

        let (new, new_dropped) = pending_task_for(&streams, Some(generation));
        // Yield so the new task has started and would show an abort.
        tokio::task::yield_now().await;

        assert!(!new.is_finished());
        assert!(!new_dropped.load(Ordering::SeqCst));
        assert_eq!(streams.reset(), (1, 2));
        assert!(new.await.expect_err("aborted").is_cancelled());
    }

    #[tokio::test]
    async fn an_older_generation_registering_after_the_reset_is_closed_at_once() {
        let streams = PageStreams::default();
        let (_, generation) = streams.reset();
        assert_eq!(generation, 1);

        let (late, dropped) = pending_task_for(&streams, Some(0));

        assert!(late.await.expect_err("aborted").is_cancelled());
        assert!(dropped.load(Ordering::SeqCst), "its guard was dropped");
        assert_eq!(streams.reset(), (0, 2), "it was never recorded");
    }

    #[tokio::test]
    async fn no_generation_registers_at_the_current_one() {
        let streams = PageStreams::default();
        streams.reset();
        let (task, dropped) = pending_task_for(&streams, None);
        tokio::task::yield_now().await;

        assert!(!task.is_finished());
        assert!(!dropped.load(Ordering::SeqCst));
        assert_eq!(streams.reset(), (1, 2));
        assert!(task.await.expect_err("aborted").is_cancelled());
    }

    #[tokio::test]
    async fn a_future_generation_counts_as_the_current_one() {
        let streams = PageStreams::default();
        let (task, _dropped) = pending_task_for(&streams, Some(9));
        tokio::task::yield_now().await;

        assert!(!task.is_finished());
        assert_eq!(streams.reset(), (1, 1));
        assert!(task.await.expect_err("aborted").is_cancelled());
    }

    #[tokio::test]
    async fn finished_tasks_are_pruned_and_not_counted() {
        let streams = PageStreams::default();
        let done = tokio::spawn(async {});
        streams.register(&done.abort_handle(), None);
        done.await.expect("the task completes");

        let (pending, _dropped) = pending_task(&streams);

        assert_eq!(
            streams.inner.lock().running.len(),
            1,
            "the finished handle was pruned"
        );
        assert_eq!(streams.reset(), (1, 1));
        assert!(pending.await.expect_err("aborted").is_cancelled());
    }
}
