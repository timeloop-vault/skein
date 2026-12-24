//! The update stream of structured Claude harnesses (#938): what each session
//! did, for the clients attached to it.
//!
//! One object for the daemon, keyed by harness id. Per harness it keeps a
//! bounded replay log of the stream's items (`started`, `update`, `ended`) so
//! an attach that comes late sees the session so far, and the attached
//! subscribers. `seq` is per harness, strictly increasing from 1 and never
//! reset (a restart of the harness only clears the log).
//!
//! A resumed session's adapter replays the earlier conversation before it
//! answers `session/load`. Those updates are bracketed in the log by the
//! [`HISTORY_BEGIN_TAG`] and [`HISTORY_END_TAG`] updates (#946). The log's
//! head (`started`, the config snapshot, the begin marker) is never evicted,
//! except that the begin marker goes together with an evicted end marker, so
//! the log never holds an open bracket.
//!
//! Locking: one mutex. An item is appended to the log and sent to every
//! subscriber under it, so all subscribers see `seq` order, and an attach
//! replays and registers under it, so it misses and doubles nothing.
//! [`StreamSink::send`] never blocks (the socket sink queues on the
//! connection's outgoing queue and closes the connection past its backlog,
//! docs/skeind-stream-sink.md), so holding the lock across it is fine. A sink
//! whose send fails is dropped, and dropped (which ends its stream) outside
//! the lock. Nothing here calls back into the runner or the phase machine.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;
use skein_proto::harness_update::{ConfigOption, HarnessUpdate};
use skein_proto::structured::StructuredStreamItem;

use crate::pty::frames::attach_id::next_attach_id;
use crate::stream_sink::StreamSink;

/// The replay log's size bound, estimated as the serialized length of its
/// items. An attach replays the whole log in one burst, so it stays well
/// under the connection's `MAX_STREAM_BACKLOG` (64 MiB) even when a page
/// attaches to many harnesses at once.
pub const LOG_CAP_BYTES: usize = 4 * 1024 * 1024;

/// The `tag` of the `unknown` update Skein logs before a resumed session's
/// replayed history; its `raw` is `{"truncated": bool}`, true when the oldest
/// history was dropped to the cap. A wire contract with app/src/structured.
pub const HISTORY_BEGIN_TAG: &str = "skein_history_begin";
/// The `tag` of the `unknown` update after the replayed history, `raw` `{}`.
/// Everything after it is live. A wire contract with app/src/structured.
pub const HISTORY_END_TAG: &str = "skein_history_end";
/// The `tag` of the `unknown` update Skein logs when a session start fails
/// (#964); its `raw` is `{"message": string}`, the user-facing sentence. A wire
/// contract with app/src/structured.
pub const START_FAILED_TAG: &str = "skein_start_failed";
/// The `tag` of the `unknown` update Skein logs when a session start drops a
/// saved option the adapter does not accept (#963); its `raw` is
/// `{"configId": string, "value": string, "current"?: string}`. A wire contract
/// with app/src/structured.
pub const OPTION_DROPPED_TAG: &str = "skein_option_dropped";

fn marker(tag: &str, raw: serde_json::Value) -> HarnessUpdate {
    HarnessUpdate::Unknown {
        tag: tag.to_owned(),
        raw,
    }
}

fn is_marker(item: &StructuredStreamItem, wanted: &str) -> bool {
    matches!(
        item,
        StructuredStreamItem::Update { update: HarnessUpdate::Unknown { tag, .. }, .. }
            if tag == wanted
    )
}

type Sink = Box<dyn StreamSink<StructuredStreamItem>>;

#[derive(Default)]
struct Entry {
    /// Items with their estimated size, oldest first.
    log: VecDeque<(StructuredStreamItem, usize)>,
    bytes: usize,
    /// Items at the front of the log that eviction skips.
    pinned: usize,
    next_seq: u64,
    session_id: Option<String>,
    running: bool,
    truncated: bool,
    subscribers: Vec<(u64, Sink)>,
    /// A start is in progress: updates wait in `pending` for the session id.
    starting: bool,
    pending: VecDeque<(HarnessUpdate, usize)>,
    pending_bytes: usize,
    /// Held updates dropped past the cap; non-zero makes the new log `truncated`.
    pending_dropped: usize,
    history: History,
}

/// The replayed history among the held updates; empty until
/// [`StructuredStream::history_replayed`].
#[derive(Default, Clone, Copy)]
struct History {
    /// How many of the oldest held updates are history.
    len: usize,
    /// The cap dropped some of it.
    truncated: bool,
}

impl Entry {
    /// Hold an update that came before the session id was known; the oldest
    /// go first past the cap, as in the log.
    fn hold(&mut self, update: HarnessUpdate, cap: usize) {
        let size = serde_json::to_vec(&update).map_or(256, |v| v.len());
        self.pending_bytes += size;
        self.pending.push_back((update, size));
        while self.pending_bytes > cap && self.pending.len() > 1 {
            if let Some((_, old)) = self.pending.pop_front() {
                self.pending_bytes -= old;
                self.pending_dropped += 1;
                if self.history.len > 0 {
                    self.history.len -= 1;
                    self.history.truncated = true;
                }
            }
        }
    }

    fn drop_pending(&mut self) {
        self.pending.clear();
        self.pending_bytes = 0;
        self.pending_dropped = 0;
        self.history = History::default();
        self.starting = false;
    }

    fn seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    /// Log the item and send it to every subscriber; the sinks that failed.
    fn push(&mut self, item: StructuredStreamItem, cap: usize) -> Vec<Sink> {
        let size = serde_json::to_vec(&item).map_or(256, |v| v.len());
        self.bytes += size;
        let mut dead = Vec::new();
        let mut kept = Vec::with_capacity(self.subscribers.len());
        for (id, sink) in std::mem::take(&mut self.subscribers) {
            if sink.send(item.clone()).is_ok() {
                kept.push((id, sink));
            } else {
                dead.push(sink);
            }
        }
        self.subscribers = kept;
        self.log.push_back((item, size));
        // The pinned head and the newest item stay, however large.
        while self.bytes > cap && self.log.len() > self.pinned + 1 {
            if let Some((item, old)) = self.log.remove(self.pinned) {
                self.bytes -= old;
                self.truncated = true;
                if is_marker(&item, HISTORY_END_TAG) {
                    self.remove_history_begin();
                }
            }
        }
        dead
    }

    /// Remove the pinned begin marker, the last of the pinned head, once its
    /// end marker is evicted: a begin with no end would make a later attach
    /// read every live item as history.
    fn remove_history_begin(&mut self) {
        let Some(at) = self.pinned.checked_sub(1) else {
            return;
        };
        let begin = self.log.get(at);
        if begin.is_some_and(|(item, _)| is_marker(item, HISTORY_BEGIN_TAG))
            && let Some((_, size)) = self.log.remove(at)
        {
            self.bytes -= size;
            self.pinned -= 1;
        }
    }
}

pub struct StructuredStream {
    state: Mutex<HashMap<String, Entry>>,
    cap_bytes: usize,
}

impl Default for StructuredStream {
    fn default() -> Self {
        Self::new()
    }
}

impl StructuredStream {
    #[must_use]
    pub fn new() -> Self {
        Self::with_cap_bytes(LOG_CAP_BYTES)
    }

    #[must_use]
    pub fn with_cap_bytes(cap_bytes: usize) -> Self {
        Self {
            state: Mutex::new(HashMap::new()),
            cap_bytes,
        }
    }

    /// Run `f` on the harness's entry, if it has one, and drop the sinks it
    /// reports dead once the lock is released.
    fn with_entry(&self, harness_id: &str, f: impl FnOnce(&mut Entry, usize) -> Vec<Sink>) {
        let dead = {
            let mut state = self.state.lock();
            state
                .get_mut(harness_id)
                .map(|entry| f(entry, self.cap_bytes))
        };
        drop(dead);
    }

    /// A start begins, before the adapter is launched: the updates that come
    /// before the session id is known are held (until
    /// [`session_started`](Self::session_started), or discarded by
    /// [`start_failed`](Self::start_failed),
    /// [`session_ended`](Self::session_ended) or another `session_starting`).
    /// The log is left as it is, so a start that fails keeps it for the
    /// subscribers and for a later attach.
    pub fn session_starting(&self, harness_id: &str) {
        let mut state = self.state.lock();
        let entry = state.entry(harness_id.to_owned()).or_default();
        entry.drop_pending();
        entry.starting = true;
    }

    /// The updates held so far are the replayed history of a resumed
    /// conversation. Ignored outside a start.
    pub fn history_replayed(&self, harness_id: &str) {
        let mut state = self.state.lock();
        if let Some(entry) = state.get_mut(harness_id)
            && entry.starting
        {
            entry.history = History {
                len: entry.pending.len(),
                truncated: entry.pending_dropped > 0,
            };
        }
    }

    /// A session started: the previous log is cleared and restarts with a
    /// `started` item, then the updates held since `session_starting`, in
    /// arrival order (any replayed history between its two markers).
    pub fn session_started(&self, harness_id: &str, session_id: &str) {
        self.session_started_with(harness_id, session_id, Vec::new());
    }

    /// [`session_started`](Self::session_started), with the session's config
    /// options as one `config_option_update` right after `started`, before
    /// the history and the held updates (a later one from the adapter supersedes it). Nothing
    /// is logged for an empty list.
    pub fn session_started_with(
        &self,
        harness_id: &str,
        session_id: &str,
        config_options: Vec<ConfigOption>,
    ) {
        self.session_started_overlaid(harness_id, session_id, config_options, |_| {});
    }

    /// [`session_started_with`](Self::session_started_with), passing each held
    /// update (not the snapshot) through `overlay` before it is logged.
    pub fn session_started_overlaid(
        &self,
        harness_id: &str,
        session_id: &str,
        config_options: Vec<ConfigOption>,
        mut overlay: impl FnMut(&mut HarnessUpdate),
    ) {
        let mut dead = Vec::new();
        {
            let mut state = self.state.lock();
            let entry = state.entry(harness_id.to_owned()).or_default();
            let mut held = std::mem::take(&mut entry.pending);
            for (update, _) in &mut held {
                overlay(update);
            }
            let history = entry.history;
            let held_truncated = entry.pending_dropped > 0;
            entry.log.clear();
            entry.bytes = 0;
            entry.truncated = held_truncated;
            entry.drop_pending();
            entry.running = true;
            entry.session_id = Some(session_id.to_owned());
            let snapshot = (!config_options.is_empty())
                .then_some(HarnessUpdate::ConfigOptionUpdate { config_options });
            entry.pinned = 1 + usize::from(snapshot.is_some()) + usize::from(history.len > 0);
            let seq = entry.seq();
            dead.extend(entry.push(
                StructuredStreamItem::Started {
                    seq,
                    session_id: session_id.to_owned(),
                },
                self.cap_bytes,
            ));
            let live = held.split_off(history.len);
            let mut replayed = Vec::new();
            if history.len > 0 {
                let raw = serde_json::json!({ "truncated": history.truncated });
                replayed.push(marker(HISTORY_BEGIN_TAG, raw));
                replayed.extend(held.into_iter().map(|(u, _)| u));
                replayed.push(marker(HISTORY_END_TAG, serde_json::json!({})));
            }
            let updates = snapshot
                .into_iter()
                .chain(replayed)
                .chain(live.into_iter().map(|(u, _)| u));
            for update in updates {
                let seq = entry.seq();
                dead.extend(
                    entry.push(StructuredStreamItem::Update { seq, update }, self.cap_bytes),
                );
            }
        }
        drop(dead);
    }

    /// One update of the running session, or held while it starts. Dropped
    /// when the harness has no entry (nothing started or attached yet).
    pub fn publish(&self, harness_id: &str, update: HarnessUpdate) {
        self.with_entry(harness_id, |entry, cap| {
            if entry.starting {
                entry.hold(update, cap);
                return Vec::new();
            }
            let seq = entry.seq();
            entry.push(StructuredStreamItem::Update { seq, update }, cap)
        });
    }

    /// The session ended; the log and the subscribers stay. While a start is
    /// in progress (no `started` yet) it discards what that start held and
    /// logs nothing; the runner reports a failed start through
    /// [`start_failed`](Self::start_failed) instead.
    pub fn session_ended(&self, harness_id: &str, reason: &str) {
        self.with_entry(harness_id, |entry, cap| {
            if entry.starting {
                entry.drop_pending();
                return Vec::new();
            }
            entry.running = false;
            let seq = entry.seq();
            entry.push(
                StructuredStreamItem::Ended {
                    seq,
                    reason: reason.to_owned(),
                },
                cap,
            )
        });
    }

    /// A start failed: what it held is discarded and one [`START_FAILED_TAG`]
    /// update is logged after whatever the log has, for the attached and the
    /// later subscribers. `code` names a refusal a client can act on. Makes
    /// the harness's entry if it has none.
    pub fn start_failed(&self, harness_id: &str, message: &str, code: Option<&str>) {
        let dead = {
            let mut state = self.state.lock();
            let entry = state.entry(harness_id.to_owned()).or_default();
            entry.drop_pending();
            let mut raw = serde_json::json!({ "message": message });
            if let Some(code) = code {
                raw["code"] = code.into();
            }
            let update = marker(START_FAILED_TAG, raw);
            let seq = entry.seq();
            entry.push(StructuredStreamItem::Update { seq, update }, self.cap_bytes)
        };
        drop(dead);
    }

    /// A saved option was dropped at the start: one [`OPTION_DROPPED_TAG`]
    /// update, logged like any other. `current` is the value the session is on,
    /// when it has the option.
    pub fn option_dropped(
        &self,
        harness_id: &str,
        config_id: &str,
        value: &str,
        current: Option<&str>,
    ) {
        let mut raw = serde_json::json!({ "configId": config_id, "value": value });
        if let Some(current) = current {
            raw["current"] = current.into();
        }
        self.publish(harness_id, marker(OPTION_DROPPED_TAG, raw));
    }

    /// Attach `sink`: `attached`, the logged items in order, `live`, then
    /// every later item. Returns the attach id. The stream ends when the
    /// sink is dropped (a failed send, a [`detach`](Self::detach), the
    /// client closing it or its connection going).
    #[must_use]
    pub fn attach(self: &Arc<Self>, harness_id: &str, sink: Sink) -> u64 {
        let attach_id = next_attach_id();
        // Before the lock: a sink that is closed already runs the hook at
        // once, and the hook takes the lock.
        let weak = Arc::downgrade(self);
        let harness = harness_id.to_owned();
        sink.on_close(Box::new(move || {
            if let Some(stream) = weak.upgrade() {
                stream.detach(&harness, attach_id);
            }
        }));
        let dead = {
            let mut state = self.state.lock();
            let entry = state.entry(harness_id.to_owned()).or_default();
            let replay = std::iter::once(StructuredStreamItem::Attached {
                session_id: entry.session_id.clone(),
                running: entry.running,
                truncated: entry.truncated,
            })
            .chain(entry.log.iter().map(|(item, _)| item.clone()))
            .chain(std::iter::once(StructuredStreamItem::Live));
            let sent = replay.into_iter().try_for_each(|item| sink.send(item));
            if sent.is_ok() {
                entry.subscribers.push((attach_id, sink));
                None
            } else {
                Some(sink)
            }
        };
        drop(dead);
        attach_id
    }

    /// Remove the subscriber; false when there is none by that id.
    pub fn detach(&self, harness_id: &str, attach_id: u64) -> bool {
        let removed = {
            let mut state = self.state.lock();
            state.get_mut(harness_id).and_then(|entry| {
                let at = entry
                    .subscribers
                    .iter()
                    .position(|(id, _)| *id == attach_id)?;
                Some(entry.subscribers.remove(at))
            })
        };
        removed.is_some()
    }

    /// The harness is gone for good: its log and subscribers go.
    pub fn forget(&self, harness_id: &str) {
        let removed = self.state.lock().remove(harness_id);
        drop(removed);
    }

    /// Every harness the stream holds an entry for.
    #[must_use]
    pub fn ids(&self) -> Vec<String> {
        self.state.lock().keys().cloned().collect()
    }
}
