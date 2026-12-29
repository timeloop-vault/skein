//! The driver around the pure [`PhaseMachine`] (#732): [`PhaseService`].
//!
//! The machine takes the time as an argument and queues its transitions in an
//! outbox; this is the part that owns the clock, the per-harness translators,
//! and (in `driver.rs`) the deadline driver and supervisor threads. It is shared by reference
//! (`Arc<PhaseService>`), every method takes `&self`, and all state sits
//! behind one `std::sync::Mutex` that is never held across a callback or any
//! I/O: the clock is read and the facts are gathered before the lock is
//! taken, and nothing is logged to a database from inside it.
//!
//! Authority: the daemon owns the phase. [`Inner::after`] turns what the
//! machine queued into [`PhaseUpdate`]s (see `stream.rs`) and pushes them onto
//! a channel under the lock; the `skein-phase-out` thread writes the
//! `harness_events` rows and emits the phase stream from there, so no
//! database write or emit happens under the mutex.

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use super::client_input::{ClientPhaseInput, RestartSource};
use super::driver::{NOT_SLEEPING, Wake};
use super::listener::PhaseListener;
use super::machine::PhaseMachine;
use super::stream::{EventRow, OutMsg, PhaseUpdate, spawn_output_thread};
use super::translate::claude::{ClaudeTranslator, apply_hook_permission};
use super::translate::hermes::{HermesHookOutcome, HermesTranslator};
use super::translate::opencode::OpencodeTranslator;
use super::typed_silence::TranscriptProbe;
use super::types::{ActivityPhase, HarnessActivity, Transition, TransitionSource};
use super::{ScreenReading, SupervisorFacts, WorkCounts};
use crate::agent_api::hermes_event::HarnessHermesHook;
use crate::db::Database;
use crate::event_sink::SharedEventSink;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_events_opencode::OpencodeEvent;
use crate::harness_work_hermes::HermesWorkEvent;

/// Epoch ms. Injected so tests drive time.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// What the service knows about a harness beyond the machine's record.
#[derive(Debug, Clone)]
pub(super) struct HarnessMeta {
    pub(super) room_id: String,
}

pub(super) struct Inner {
    pub(super) machine: PhaseMachine,
    pub(super) claude: HashMap<String, ClaudeTranslator>,
    pub(super) opencode: HashMap<String, OpencodeTranslator>,
    pub(super) hermes: HashMap<String, HermesTranslator>,
    pub(super) meta: HashMap<String, HarnessMeta>,
    /// To the `skein-phase-out` thread; sent to only under the lock, so the
    /// order of rows and events is the lock order.
    pub(super) out: Sender<OutMsg>,
    /// Where updates are stamped (under the lock) and, from the output
    /// thread, delivered. Its seq is the per-daemon event seq.
    pub(super) events: SharedEventSink,
    /// The last update emitted per harness (without transitions), for the
    /// `lastOutputAt` throttle. Dropped on forget.
    pub(super) last_emitted: HashMap<String, PhaseUpdate>,
    /// `(id, room id)` of harnesses forgotten since the last `after`.
    pub(super) pending_forgets: Vec<(String, String)>,
    /// Set by the deadline driver's tick: the next `after` also considers
    /// unmarked harnesses (a whole-machine pass, run on a wake, never on a
    /// timer). Registry changes made by events are marked, not swept.
    pub(super) sweep: bool,
    /// The instant the deadline driver sleeps until (`driver::NOT_SLEEPING`
    /// when it is not asleep): an input with an earlier deadline wakes it.
    pub(super) driver_armed: i64,
    /// A send to the output thread has failed (and was logged, once).
    pub(super) send_failed: bool,
    /// The one listener (#733) and the spawns it has not yet been told of.
    pub(super) listener: Option<PhaseListener>,
    pub(super) pending_spawns: Vec<String>,
}

impl Inner {
    fn new(out: Sender<OutMsg>, events: SharedEventSink) -> Self {
        Self {
            machine: PhaseMachine::default(),
            claude: HashMap::new(),
            opencode: HashMap::new(),
            hermes: HashMap::new(),
            meta: HashMap::new(),
            out,
            events,
            last_emitted: HashMap::new(),
            pending_forgets: Vec::new(),
            sweep: false,
            driver_armed: NOT_SLEEPING,
            send_failed: false,
            listener: None,
            pending_spawns: Vec::new(),
        }
    }

    /// Queue a message for the output thread. The receiver is gone only if
    /// that thread died or never started; say so once, then keep going (the
    /// machine still runs).
    pub(super) fn send(&mut self, msg: OutMsg) {
        if self.out.send(msg).is_err() && !self.send_failed {
            self.send_failed = true;
            tracing::error!(
                target: "skein::phase",
                "phase output thread is gone; phase rows and events are being lost"
            );
        }
    }

    /// Runs after every mutating call and every tick, still under the lock:
    /// queues the phase updates for the output thread (see `stream.rs`).
    fn after(&mut self) {
        let mut transitions: BTreeMap<String, Vec<Transition>> = BTreeMap::new();
        for t in self.machine.drain_transitions() {
            // A transition of an id the service has forgotten (or never
            // knew) writes no row and makes no stream update.
            if self.meta.contains_key(&t.harness_id) {
                transitions.entry(t.harness_id.clone()).or_default().push(t);
            }
        }
        let changed = self.machine.drain_changed();
        let armed = self.machine.drain_delegation_armed();
        self.publish(transitions, changed, armed);
    }

    /// What the webview's `forgetViewState` did on every unmount
    /// (`terminalEnsureApply.ts`): the record, both registries, the mute
    /// window, the screen state and reading, and the translators. A fresh
    /// spawn replaces the record, so adapter state tied to the old process
    /// is dead and the runner attaches the adapters again. Unlike
    /// [`PhaseService::forget`] it keeps `meta`.
    fn forget_machine(&mut self, id: &str) {
        self.machine.forget(id);
        self.machine.subagents_mut().forget(id);
        self.machine.background_tasks_mut().forget(id);
        self.drop_translators(id);
    }

    /// The body of [`PhaseService::spawned`].
    fn spawn_record(&mut self, id: &str, room_id: &str, injected: bool, now: i64) {
        self.forget_machine(id);
        self.machine.spawned(id, now);
        self.machine.set_injected(id, injected);
        self.pending_spawns.push(id.to_owned());
        self.meta.insert(
            id.to_owned(),
            HarnessMeta {
                room_id: room_id.to_owned(),
            },
        );
    }

    /// `StartFailed`: a spawn that produced no process, so `spawned` then
    /// `exited` at one instant. A record already `exited` is left alone.
    fn start_failed(&mut self, id: &str, room_id: &str, now: i64) {
        let exited = self
            .machine
            .get(id)
            .is_some_and(|a| a.phase == ActivityPhase::Exited);
        if exited && self.meta.contains_key(id) {
            return;
        }
        self.spawn_record(id, room_id, false, now);
        self.machine.exited(id, None, now);
    }

    /// `RestartRequested`: one row, nothing else (no machine change, no
    /// stream update).
    fn restart_requested(&mut self, id: &str, room_id: &str, source: RestartSource, now: i64) {
        let rec = self.machine.get(id);
        let row = EventRow {
            harness_id: id.to_owned(),
            room_id: room_id.to_owned(),
            from: rec.map_or("unknown", |a| a.phase.as_str()).to_owned(),
            to: ActivityPhase::Spawning.as_str(),
            at_ms: now,
            has_user_input: rec.is_some_and(|a| a.has_user_input),
            source: source.as_str(),
        };
        self.send(OutMsg::Row(row));
    }

    fn drop_translators(&mut self, id: &str) {
        self.claude.remove(id);
        self.opencode.remove(id);
        self.hermes.remove(id);
    }
}

/// See the module docs.
pub struct PhaseService {
    pub(super) inner: Mutex<Inner>,
    /// #1080, see `typed_silence.rs`.
    pub(super) transcript_probe: OnceLock<TranscriptProbe>,
    pub(super) clock: Clock,
    /// What the driver and supervisor threads sleep on; closed on drop.
    pub(super) wake: Arc<Wake>,
    /// A test service's database and the directory it lives in.
    #[cfg(test)]
    pub(super) test_state: Option<(tempfile::TempDir, Arc<Database>)>,
    /// Driver passes that ran the machine tick.
    #[cfg(test)]
    pub(super) driver_ticks: std::sync::atomic::AtomicUsize,
    /// Whole-machine `next_deadline` scans.
    #[cfg(test)]
    pub(super) deadline_scans: std::sync::atomic::AtomicUsize,
}

fn system_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

impl PhaseService {
    /// With the system clock. `db` receives the `harness_events` rows and
    /// `events` the phase stream.
    #[must_use]
    pub fn new(db: Arc<Database>, events: SharedEventSink) -> Arc<Self> {
        Self::with_clock(Arc::new(system_now_ms), db, events)
    }

    #[must_use]
    pub fn with_clock(clock: Clock, db: Arc<Database>, events: SharedEventSink) -> Arc<Self> {
        let (tx, rx) = channel();
        // `None` (logged): updates are then dropped, the machine still runs.
        drop(spawn_output_thread(rx, db, Arc::clone(&events)));
        Arc::new(Self {
            inner: Mutex::new(Inner::new(tx, events)),
            transcript_probe: OnceLock::new(),
            clock,
            wake: Arc::new(Wake::default()),
            #[cfg(test)]
            test_state: None,
            #[cfg(test)]
            driver_ticks: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            deadline_scans: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    /// Register the one listener (#733), replacing any earlier one. It runs
    /// under the service lock: see [`super::listener`].
    pub fn set_listener(&self, listener: PhaseListener) {
        self.lock().listener = Some(listener);
    }

    /// The clock this service reads, for callers that must share its time.
    #[must_use]
    pub fn clock(&self) -> Clock {
        Arc::clone(&self.clock)
    }

    /// Run `f` on the state at one instant: read the clock first, then lock,
    /// mutate, run [`Inner::after`], unlock. A panic in another caller must
    /// not stop phase tracking for good, so a poisoned lock is taken over.
    ///
    /// For a call that concerns no single harness: when the deadline driver
    /// is asleep this scans the whole machine for an earlier deadline and
    /// wakes it. Calls that name a harness use [`Self::with_for`].
    pub(super) fn with<R>(&self, f: impl FnOnce(&mut Inner, i64) -> R) -> R {
        self.with_at((self.clock)(), f)
    }

    /// [`Self::with`] at an instant the caller has already read.
    pub(super) fn with_at<R>(&self, now: i64, f: impl FnOnce(&mut Inner, i64) -> R) -> R {
        let mut g = self.lock();
        let r = f(&mut g, now);
        g.after();
        if g.driver_armed != NOT_SLEEPING {
            let d = self.scan_deadline(&g, now);
            self.wake_if_earlier(&mut g, d);
        }
        r
    }

    /// [`Self::with`] for an input about one harness: only that harness's
    /// deadline can have moved earlier, so only it is compared with the
    /// instant the driver sleeps until. No whole-machine scan: the PTY output
    /// path runs through here on every chunk.
    pub(super) fn with_for<R>(&self, id: &str, f: impl FnOnce(&mut Inner, i64) -> R) -> R {
        let now = (self.clock)();
        let mut g = self.lock();
        let r = f(&mut g, now);
        g.mark_if_view_changed(id);
        g.after();
        if g.driver_armed != NOT_SLEEPING {
            let d = g.machine.harness_deadline(id, now);
            self.wake_if_earlier(&mut g, d);
        }
        r
    }

    pub(super) fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    // ---- lifecycle ------------------------------------------------------

    /// A spawn resolved. A respawn of a known id starts clean, as in TS where
    /// every unmount runs `forgetViewState` before the next `spawned`: the
    /// old process's record, registries, mute window, screen state and
    /// adapter state are all dropped first.
    pub fn spawned(&self, id: &str, room_id: &str, injected: bool) {
        self.with_for(id, |s, now| s.spawn_record(id, room_id, injected, now));
    }

    /// Ignored for an id the service does not know, so a late exit cannot
    /// resurrect a forgotten harness. (The pure machine still records one, as
    /// TS does.)
    pub fn exited(&self, id: &str, code: Option<i32>) {
        self.with_for(id, |s, now| {
            if s.meta.contains_key(id) {
                s.machine.exited(id, code, now);
            }
        });
    }

    /// Drop every trace of a harness: record, registries, translators and
    /// its `meta`.
    pub fn forget(&self, id: &str) {
        self.with_for(id, |s, _| {
            s.forget_machine(id);
            if let Some(m) = s.meta.remove(id) {
                s.pending_forgets.push((id.to_owned(), m.room_id));
            }
        });
    }

    // ---- PTY ------------------------------------------------------------

    pub fn record_output(&self, id: &str, chunk: &str) {
        self.with_for(id, |s, now| s.machine.record_output(id, Some(chunk), now));
    }

    // ---- adapters -------------------------------------------------------

    pub fn claude_attached(&self, id: &str) {
        self.with_for(id, |s, now| {
            s.claude
                .entry(id.to_owned())
                .or_default()
                .attached(&mut s.machine, id, now);
        });
    }

    pub fn claude_event(&self, id: &str, event: &ClaudeEvent) {
        // No attached translator: the event is dropped, never creates one.
        self.with_for(id, |s, now| {
            if let Some(t) = s.claude.get_mut(id) {
                t.apply(&mut s.machine, id, event, now);
            }
        });
    }

    pub fn claude_detached(&self, id: &str) {
        self.with_for(id, |s, now| {
            if let Some(t) = s.claude.get_mut(id) {
                t.detached(&mut s.machine, id, now);
            }
        });
    }

    /// `sidecar`: the adapter subscribes to a v2 sidecar, not to the TUI's
    /// own server (#1199).
    pub fn opencode_attached(&self, id: &str, sidecar: bool) {
        self.with_for(id, |s, now| {
            s.opencode
                .entry(id.to_owned())
                .or_default()
                .attached(&mut s.machine, id, now);
            if sidecar {
                s.machine.mark_sidecar_adapter(id);
            }
        });
    }

    pub fn opencode_event(&self, id: &str, event: &OpencodeEvent) {
        self.with_for(id, |s, now| {
            if let Some(t) = s.opencode.get_mut(id) {
                t.apply(&mut s.machine, id, event, now);
            }
        });
    }

    pub fn opencode_detached(&self, id: &str) {
        self.with_for(id, |s, now| {
            if let Some(t) = s.opencode.get_mut(id) {
                t.detached(&mut s.machine, id, now);
            }
        });
    }

    /// A fresh Hermes binding replaces the old translator, as TS's
    /// `createHermesBinding` does: the old binding is disposed first
    /// (permission released, authority detached, work cleared).
    pub fn hermes_attached(&self, id: &str, bound_session_id: Option<String>) {
        self.with_for(id, |s, now| {
            if let Some(old) = s.hermes.get_mut(id) {
                old.detached(&mut s.machine, id, now);
            }
            let mut t = HermesTranslator::new(bound_session_id);
            t.attached(&mut s.machine, id, now);
            s.hermes.insert(id.to_owned(), t);
        });
    }

    /// The outcome is what the client still has to do: it claims the session
    /// id and ends the turn's action rows from the hook event it receives.
    /// Dropped (default outcome) when no binding is attached, as TS's
    /// `bindings.get(id)?.handle`.
    pub fn hermes_hook(&self, id: &str, hook: &HarnessHermesHook) -> HermesHookOutcome {
        self.with_for(id, |s, now| {
            s.hermes
                .get_mut(id)
                .map(|t| t.apply_hook(&mut s.machine, id, hook, now))
                .unwrap_or_default()
        })
    }

    pub fn hermes_work(&self, id: &str, event: &HermesWorkEvent) {
        self.with_for(id, |s, now| {
            if let Some(t) = s.hermes.get_mut(id) {
                t.apply_work(&mut s.machine, id, event, now);
            }
        });
    }

    pub fn hermes_detached(&self, id: &str) {
        self.with_for(id, |s, now| {
            if let Some(t) = s.hermes.get_mut(id) {
                t.detached(&mut s.machine, id, now);
            }
        });
    }

    /// Claude's `PermissionRequest` command hook (#86). `agent_type` and
    /// `agent_id` name the subagent that opened the dialog (#298).
    pub fn claude_permission_hook(
        &self,
        id: &str,
        tool_name: Option<&str>,
        agent_type: Option<&str>,
        agent_id: Option<&str>,
    ) {
        self.with_for(id, |s, now| {
            apply_hook_permission(&mut s.machine, id, tool_name, agent_type, agent_id, now);
        });
    }

    // ---- client inputs --------------------------------------------------

    /// One input only the webview can observe. See [`ClientPhaseInput`].
    ///
    /// `client` is the socket connection that sent it (`None`: none). Only the
    /// induced-output mute is kept per client; the rest counts from anyone.
    pub fn client_input(&self, id: &str, client: Option<u64>, input: ClientPhaseInput) {
        self.with_for(id, |s, now| match input {
            ClientPhaseInput::Input {
                data,
                empty_composer,
            } => s.machine.record_input(id, &data, empty_composer, now),
            ClientPhaseInput::MuteInducedOutput => s.machine.mute_induced_output(id, client, now),
            ClientPhaseInput::LaunchSignal => {
                s.machine
                    .note_launch_signal(id, TransitionSource::L2c1ClaudeSessionStart, now);
            }
            ClientPhaseInput::SessionSwitched { switch } => {
                s.machine.session_switched(id, switch, now);
            }
            // These two need the stored room and a liveness check, which only
            // the runner has (`HarnessRunner::client_phase_input`).
            ClientPhaseInput::StartFailed | ClientPhaseInput::RestartRequested { .. } => {
                tracing::debug!(
                    target: "skein::phase",
                    harness = %id,
                    "start/restart input dropped: it must come through the runner"
                );
            }
        });
    }

    /// A client connection closed: end its induced-output mute windows. No
    /// phase changes and no deadline depends on a mute, so nothing publishes.
    pub fn client_disconnected(&self, client: u64) {
        let now = (self.clock)();
        self.lock().machine.drop_client(client, now);
    }

    /// The daemon's own reading of a harness's rendered screen; `None` clears
    /// it. The tick acts on the stored reading.
    pub(crate) fn set_screen_reading(&self, id: &str, reading: Option<ScreenReading>) {
        self.with_for(id, |s, _now| s.machine.set_screen_reading(id, reading));
    }

    /// A prompt the daemon's own delivery submitted (#733).
    pub(crate) fn prompt_submitted(&self, id: &str) {
        self.with_for(id, |s, now| s.machine.note_prompt_submitted(id, now));
    }

    /// A mail nudge's lost first paste (#404).
    pub(crate) fn recover_unheard_silence(&self, id: &str) {
        self.with_for(id, |s, now| s.machine.recover_unheard_silence(id, now));
    }

    /// `StartFailed` for a harness the caller has verified is stored in
    /// `room_id` and has no live process.
    pub(crate) fn start_failed(&self, id: &str, room_id: &str) {
        self.with_for(id, |s, now| s.start_failed(id, room_id, now));
    }

    /// `RestartRequested` for a harness the caller has verified is stored in
    /// `room_id`.
    pub(crate) fn restart_requested(&self, id: &str, room_id: &str, source: RestartSource) {
        self.with_for(id, |s, now| s.restart_requested(id, room_id, source, now));
    }

    // ---- tick -----------------------------------------------------------

    /// One synchronous pass of the whole background scan: the machine's tick,
    /// then the supervisor, with a stream sweep. The running service does not
    /// call this: the deadline driver ticks at deadlines and the supervisor
    /// pass runs on its own thread (`driver.rs`). It is the way a test drives
    /// both at an instant of its choosing. `facts` is what only the caller
    /// knows (live attaches, mail, transcript samples); gather it before
    /// calling, it is not read under the lock.
    pub fn tick_once(&self, facts: &SupervisorFacts) {
        let now = (self.clock)();
        self.stand_down_typed_silence(now);
        self.with_at(now, |s, now| {
            s.sweep = true;
            s.machine.tick(now);
            for v in s.machine.supervise(facts, now) {
                tracing::debug!(target: "skein::supervisor", violation = ?v, "supervisor");
            }
        });
    }

    // ---- reads ----------------------------------------------------------

    #[must_use]
    pub fn phase_snapshot(&self) -> BTreeMap<String, ActivityPhase> {
        self.lock().machine.phase_snapshot()
    }

    /// Every harness id to its record's `spawned_at`: one lock round trip.
    #[must_use]
    pub fn spawned_at_snapshot(&self) -> BTreeMap<String, i64> {
        self.lock().machine.spawned_at_snapshot()
    }

    /// One update per known harness, current state, no transitions, all at
    /// the per-daemon event seq (shared with every other event, so phase
    /// seqs rise but are not contiguous): a client that listens first and
    /// then reads this drops every stream update with `seq <=` the
    /// snapshot's.
    #[must_use]
    pub fn stream_snapshot(&self) -> Vec<PhaseUpdate> {
        self.lock().snapshot()
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<HarnessActivity> {
        self.lock().machine.get(id).cloned()
    }

    #[must_use]
    pub fn work_snapshot<'a>(
        &self,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> BTreeMap<String, WorkCounts> {
        self.lock().machine.work_snapshot(ids)
    }
}
