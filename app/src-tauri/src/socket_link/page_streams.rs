//! The stream forwarders that belong to the webview's current page (#902).
//!
//! A forwarder (`forward.rs`) ends only when the daemon ends its stream, an
//! item fails to decode, or the sink errors. Tauri's `Channel::send` keeps
//! returning `Ok` after the page that made the channel is gone (it evals into
//! the new page, where the callback id is unknown), so without help every
//! forwarder of a reloaded page would run on until the socket closed. This
//! registry holds one abort handle per forwarder so the page's own boot call
//! (`page_streams_reset`) can end them all. The trigger is that call, not
//! Tauri's page-load event: wry raises it from the native commit callbacks
//! with no frame filter, so a navigating child iframe (the design pane) might
//! fire it and close every live terminal stream. Aborting drops the pump
//! future and with it the `StreamReceiver`, whose guard sends `StreamClose`;
//! nothing in that drop awaits.
//!
//! No Tauri types here, so it is testable on its own. One `Arc` lives for the
//! whole app and is handed to every `SocketLink`, because the link is
//! replaced on reconnect and the page outlives it.

use parking_lot::Mutex;
use tokio::task::AbortHandle;

/// The running forwarders, in spawn order.
#[derive(Default)]
pub(crate) struct PageStreams {
    running: Mutex<Vec<AbortHandle>>,
}

impl PageStreams {
    /// Records a forwarder. Finished ones are dropped first, so the list
    /// stays about as long as the number of live streams over a long session.
    pub(crate) fn register(&self, handle: AbortHandle) {
        let mut running = self.running.lock();
        running.retain(|h| !h.is_finished());
        running.push(handle);
    }

    /// Aborts every recorded forwarder and forgets them. Returns how many were
    /// still running, for the log.
    pub(crate) fn close_all(&self) -> usize {
        let handles = std::mem::take(&mut *self.running.lock());
        // Abort outside the lock: a dropped receiver takes the client's own lock.
        handles
            .iter()
            .filter(|h| !h.is_finished())
            .map(AbortHandle::abort)
            .count()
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

    /// A task that owns a guard and never finishes by itself.
    pub(crate) fn pending_task(streams: &PageStreams) -> (JoinHandle<()>, Arc<AtomicBool>) {
        let dropped = Arc::new(AtomicBool::new(false));
        let guard = DropFlag(Arc::clone(&dropped));
        let task = tokio::spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        });
        streams.register(task.abort_handle());
        (task, dropped)
    }

    #[tokio::test]
    async fn close_all_aborts_every_running_task_and_drops_what_it_owns() {
        let streams = PageStreams::default();
        let tasks: Vec<_> = (0..3).map(|_| pending_task(&streams)).collect();

        assert_eq!(streams.close_all(), 3);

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
    async fn a_second_close_all_closes_nothing() {
        let streams = PageStreams::default();
        let (task, _dropped) = pending_task(&streams);

        assert_eq!(streams.close_all(), 1);
        assert_eq!(streams.close_all(), 0);
        assert!(task.await.expect_err("aborted").is_cancelled());
    }

    #[tokio::test]
    async fn a_task_registered_after_close_all_is_left_running() {
        let streams = PageStreams::default();
        let (old, _old_dropped) = pending_task(&streams);
        assert_eq!(streams.close_all(), 1);
        assert!(old.await.expect_err("aborted").is_cancelled());

        let (new, new_dropped) = pending_task(&streams);
        // Yield so the new task has started and would show an abort.
        tokio::task::yield_now().await;

        assert!(!new.is_finished());
        assert!(!new_dropped.load(Ordering::SeqCst));
        assert_eq!(streams.close_all(), 1);
        assert!(new.await.expect_err("aborted").is_cancelled());
    }

    #[tokio::test]
    async fn finished_tasks_are_pruned_and_not_counted() {
        let streams = PageStreams::default();
        let done = tokio::spawn(async {});
        streams.register(done.abort_handle());
        done.await.expect("the task completes");

        let (pending, _dropped) = pending_task(&streams);

        assert_eq!(
            streams.running.lock().len(),
            1,
            "the finished handle was pruned"
        );
        assert_eq!(streams.close_all(), 1);
        assert!(pending.await.expect_err("aborted").is_cancelled());
    }
}
