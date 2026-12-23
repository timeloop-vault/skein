//! Reconciling the runner against the records in both directions (#759).
//!
//! The record says what should run (`desiredRun`) and which generation of it
//! (`restartGen`, `launch`): a [`RunSpec`]. The runner remembers the spec of
//! the last start ATTEMPT per harness (`applied`, whether the attempt spawned,
//! was refused or failed). A harness whose record wants it running and whose
//! spec differs from the applied one is started (nothing applied yet) or
//! restarted (a differing spec), exactly once: the comparison and the update
//! of `applied` both happen in `ensure_running`, under the harness's spawn
//! gate. A process that exits on its own at an unchanged spec stays exited.
//!
//! Stops are synchronous (the room store's observer thread does them, as
//! before); starts run on the `skein-runner-reconcile` worker, which the
//! observer pokes, because a start is seconds long and the observer runs on a
//! client's write call.

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use skein_proto::harness_started::StartInitiator;
use skein_proto::rooms::{Harness, LaunchMode, RepoIdentity, Room};

use super::gates::wanted;
use super::{EnsureError, EnsureRequest, HarnessRunner, Refusal};
use crate::agents::AgentListDto;
use crate::harness_argv::{AgentVerdict, validate_agent};
use crate::harness_kind::HarnessKind;
use crate::room_gate::{apply_verdicts, evaluate_room};

/// What a start of a harness is derived from besides the record's identity:
/// a change here is a restart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RunSpec {
    restart_gen: u64,
    /// `None` in the record reads as `Tool`.
    launch: LaunchMode,
    /// The structured front end (#937); `None` and `Pty` are both false.
    structured: bool,
}

impl RunSpec {
    pub(super) fn of(h: &Harness) -> Self {
        Self {
            restart_gen: h.restart_generation(),
            // A structured harness has no post-exit shell (#937): a launch
            // written on its record is no restart.
            launch: if h.is_structured() {
                LaunchMode::Tool
            } else {
                h.launch.clone().unwrap_or(LaunchMode::Tool)
            },
            structured: h.is_structured(),
        }
    }
}

/// One harness `start_wanted` found to start.
struct Todo {
    room_id: String,
    harness_id: String,
    spec: RunSpec,
    /// The stored `--agent` name, when set.
    agent: Option<String>,
    /// The harness's folder, else the room's.
    cwd: Option<String>,
    kind: Option<HarnessKind>,
}

/// A coalescing wake-up for the worker.
#[derive(Default)]
pub(super) struct Poke {
    state: Mutex<PokeState>,
    cv: Condvar,
}

#[derive(Default)]
struct PokeState {
    pending: bool,
    /// A size note only (#842): the worker flushes sizes, nothing else.
    size: bool,
    closed: bool,
}

impl Poke {
    pub(super) fn poke(&self) {
        self.state.lock().pending = true;
        self.cv.notify_one();
    }

    /// Wake the worker for a size flush only: no room look, no start pass.
    pub(super) fn poke_size(&self) {
        self.state.lock().size = true;
        self.cv.notify_one();
    }

    pub(super) fn close(&self) {
        self.state.lock().closed = true;
        self.cv.notify_all();
    }

    /// Wait for a poke, or until `timeout` passes (`None`: no limit).
    fn wait(&self, timeout: Option<Duration>) -> Wake {
        let deadline = timeout.map(|t| Instant::now() + t);
        let mut s = self.state.lock();
        while !s.pending && !s.size && !s.closed {
            match deadline {
                Some(d) => {
                    if self.cv.wait_until(&mut s, d).timed_out() {
                        break;
                    }
                }
                None => self.cv.wait(&mut s),
            }
        }
        if s.closed {
            return Wake::Closed;
        }
        if s.pending {
            s.pending = false;
            s.size = false;
            return Wake::Poked;
        }
        if s.size {
            s.size = false;
            return Wake::Size;
        }
        Wake::Timeout
    }
}

/// Why [`Poke::wait`] returned.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wake {
    Poked,
    /// A view size was noted: flush sizes only.
    Size,
    Timeout,
    Closed,
}

impl HarnessRunner {
    /// Stop what the records no longer want, and poke the worker to start what
    /// they want and the runner has not applied. Called by the room store's
    /// observer after each applied batch, so it never spawns on that thread.
    ///
    /// Two concurrent applies can run their observers in either order, so the
    /// batch's own snapshot may be older than the store: the current records
    /// are read here and `_batch` is ignored.
    pub fn reconcile(&self, _batch: &[Room]) {
        self.stop_unwanted();
        self.poke.poke();
    }

    /// [`reconcile`](Self::reconcile) with the starts done on the calling
    /// thread, which returns when they have all been attempted. For tests and
    /// the daemon's start-up.
    pub fn reconcile_now(&self) {
        self.stop_unwanted();
        self.start_wanted();
    }

    /// Ask the worker to start what the records want and the runner has not
    /// applied, without waiting for it (the daemon's start-up, and a client's
    /// rooms load, which must not wait for spawns). Stops nothing.
    ///
    /// Also asks the worker to look at every room's folder again (#842): the
    /// load itself does no gate work, so it never waits for the disk.
    pub fn request_reconcile(&self) {
        // The rooms load is done: from now on the worker may start things.
        self.starts_armed
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.reevaluate_all
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.poke.poke();
    }

    /// Kills happen after `entries` is released; no spawn gate is taken (a
    /// spawn's own record write-back re-enters the observer on the
    /// gate-holding thread).
    fn stop_unwanted(&self) {
        let rooms = self.store.rooms();
        // A harness the records no longer want, or whose record says stopped,
        // forgets its applied spec: the spec (restart_gen + launch) does not
        // change on a stop/run flip, so keeping it would leave a harness set
        // running again unstarted. (An explicit `stop_harness` call does not
        // pass here and keeps its spec, so a stopped process stays down.)
        self.applied
            .lock()
            .retain(|id, _| wanted(&rooms, id) && wants_run(&rooms, id));
        let stop: Vec<String> = self
            .entries
            .lock()
            .keys()
            .filter(|id| !wanted(&rooms, id) || !wants_run(&rooms, id))
            .cloned()
            .collect();
        for id in stop {
            tracing::info!(harness = %id, "harness runner: records no longer want it running; stopping");
            self.stop_unlocked(&id);
        }
        // Structured sessions (#937): the end of one can wait for the adapter,
        // which this (a client's write) thread must not.
        for id in self.structured_unwanted(|id| !wanted(&rooms, id) || !wants_run(&rooms, id)) {
            tracing::info!(harness = %id, "harness runner: records no longer want the structured session; stopping");
            self.stop_structured(&id, true);
            self.phase.forget(&id);
            self.adapters.detach(&id);
        }
        // The stream of a harness that is gone for good (a merely stopped one
        // keeps its log).
        self.forget_unwanted_streams();
    }

    /// Start or restart every harness whose record wants it running and whose
    /// spec is not the applied one. Failures are logged, never retried here:
    /// the attempt is recorded, so only a spec change or a client's ensure
    /// tries again.
    fn start_wanted(&self) {
        if self.is_shutting_down() {
            return;
        }
        let todo: Vec<Todo> = {
            let rooms = self.store.rooms();
            let applied = self.applied.lock();
            rooms
                .iter()
                // A gated room is not attempted (#842); the edit that lifts
                // its gate pokes the worker, and the harnesses start then.
                .filter(|r| r.archived.is_none() && r.gate.is_none())
                .flat_map(|r| r.harnesses.iter().map(move |h| (r, h)))
                .filter(|(_, h)| {
                    HarnessKind::from_name(&h.kind).is_some_and(HarnessKind::has_pty)
                        && h.wants_run()
                        && applied.get(&h.id) != Some(&RunSpec::of(h))
                })
                .map(|(r, h)| Todo {
                    room_id: r.id.clone(),
                    harness_id: h.id.clone(),
                    spec: RunSpec::of(h),
                    agent: h.agent.clone().filter(|a| !a.trim().is_empty()),
                    cwd: h.cwd.clone().or_else(|| r.cwd.clone()),
                    kind: HarnessKind::from_name(&h.kind),
                })
                .collect()
        };
        // One CLI listing per (kind, folder) for this pass, not per harness.
        let mut listings: HashMap<(&'static str, String), AgentListDto> = HashMap::new();
        for Todo {
            room_id,
            harness_id,
            spec,
            agent,
            cwd,
            kind,
        } in todo
        {
            // A structured harness skips the agent-list check below: the
            // session verifies the agent itself (the adapter's `configOptions`
            // reply must name it) and fails the start loudly when it is not
            // accepted, so no CLI listing is needed.
            //
            // Only a FIRST start is refused for a vanished agent: with a
            // process already here, a changed spec (a restart) goes through
            // `ensure_running` like any other, or it would be marked applied
            // without restarting.
            let first_start = !self.entries.lock().contains_key(&harness_id);
            if first_start
                && !spec.structured
                && let (Some(agent), Some(kind), Some(cwd)) = (&agent, kind, &cwd)
                && kind.takes_agent()
            {
                let listing = listings
                    .entry((kind.as_str(), cwd.clone()))
                    .or_insert_with(|| {
                        let lister = Arc::clone(&*self.agent_lister.lock());
                        lister(kind, cwd)
                    });
                if let AgentVerdict::Unknown { .. } = validate_agent(Some(agent), listing) {
                    tracing::info!(
                        harness = %harness_id,
                        agent = %agent,
                        "harness runner: stored agent is gone; not starting (a client's ensure still can)"
                    );
                    // A refused start, recorded like any other attempt.
                    self.applied.lock().insert(harness_id, spec);
                    continue;
                }
            }
            let req = EnsureRequest {
                room_id,
                harness_id: harness_id.clone(),
                rows: 0,
                cols: 0,
                env_profile: None,
                restart: false,
                expect_cmd: None,
                expect_launch: None,
                initiator: StartInitiator::Reconcile,
            };
            match self.ensure_running(&req, None) {
                Ok(out) => {
                    tracing::info!(harness = %harness_id, started = out.started, "harness runner: reconciled");
                }
                // A structured harness has no terminal: this is how its ensure
                // reports "started, nothing to attach" (#937).
                Err(EnsureError::Refused(Refusal::Structured)) => {
                    tracing::info!(harness = %harness_id, "harness runner: reconciled structured session");
                }
                Err(e) => {
                    tracing::warn!(harness = %harness_id, code = e.code(), "harness runner: reconcile start did not run");
                }
            }
        }
    }

    /// One start pass of the worker (`start_wanted`), unless the worker is not
    /// yet armed: nothing starts before a successful rooms load has called
    /// `request_reconcile`. The first skipped pass is logged, later ones are
    /// not.
    fn start_pass(&self) {
        if !self.starts_armed.load(std::sync::atomic::Ordering::SeqCst) {
            if !self
                .unarmed_skip_logged
                .swap(true, std::sync::atomic::Ordering::SeqCst)
            {
                tracing::info!(
                    "harness runner: start pass skipped, no rooms load has armed the worker yet"
                );
            }
            return;
        }
        self.start_wanted();
    }

    /// Look at the folder of the open (`archived == false`) or the archived
    /// rooms whose `(cwd, archived, identity)` differs from what `seen` holds for their
    /// id, and store the verdicts (#842). This is how a load, a create, an
    /// unarchive or a repoint is judged, whoever asked for it. Runs on the
    /// worker thread with no lock held while the disk is read. A failed write
    /// is logged and the rooms stay unseen, so the next pass tries again.
    fn reevaluate_changed_rooms(&self, seen: &mut HashMap<String, RoomLook>, archived: bool) {
        let Some(rooms) = self.store.rooms_if_loaded() else {
            return;
        };
        seen.retain(|id, _| rooms.iter().any(|r| &r.id == id));
        let changed: Vec<&Room> = rooms
            .iter()
            .filter(|r| r.archived.is_some() == archived)
            .filter(|r| seen.get(&r.id) != Some(&room_look(r)))
            .collect();
        if changed.is_empty() {
            return;
        }
        let verdicts: Vec<_> = changed.iter().map(|r| evaluate_room(r)).collect();
        match apply_verdicts(&self.store, &verdicts) {
            Ok(n) => {
                if n > 0 {
                    tracing::info!(rooms = n, "room gate: updated after a folder change");
                }
                // Record the look the room holds once the verdict is applied
                // (a first identity backfill included), so the poke the write
                // causes finds nothing changed.
                for (r, v) in changed.into_iter().zip(&verdicts) {
                    let mut look = room_look(r);
                    if look.2.is_none() {
                        look.2.clone_from(&v.repo_identity);
                    }
                    seen.insert(r.id.clone(), look);
                }
            }
            Err(e) => tracing::warn!(error = %e, "room gate: storing the verdicts failed"),
        }
    }

    /// One full worker pass for a poke: the open rooms are judged before the
    /// starts (a start sees the verdict), the archived rooms (identity
    /// backfill only) after them. A load asked for a full look at every room.
    fn poked_pass(&self, seen: &mut HashMap<String, RoomLook>) {
        let armed =
            self.starts_armed.load(std::sync::atomic::Ordering::SeqCst) && !self.is_shutting_down();
        if armed {
            if self
                .reevaluate_all
                .swap(false, std::sync::atomic::Ordering::SeqCst)
            {
                seen.clear();
            }
            self.reevaluate_changed_rooms(seen, false);
        }
        self.start_pass();
        if armed {
            self.reevaluate_changed_rooms(seen, true);
        }
    }

    /// Test-only: one poked pass of the worker, on the calling thread, with
    /// the caller's `seen` map standing in for the worker's.
    #[cfg(test)]
    pub(crate) fn worker_pass_now(&self, seen: &mut HashMap<String, RoomLook>) {
        self.poked_pass(seen);
    }

    /// The `skein-runner-reconcile` worker: one pass per (coalesced) poke.
    /// Holds the runner weakly and ends when it is dropped. Runs with
    /// `runtime` entered (#846).
    pub(super) fn spawn_worker(self: &Arc<Self>, runtime: tokio::runtime::Handle) {
        let weak: Weak<Self> = Arc::downgrade(self);
        let poke = Arc::clone(&self.poke);
        let spawned = std::thread::Builder::new()
            .name("skein-runner-reconcile".to_owned())
            .spawn(move || {
                // #846: a plain thread has no runtime, and the probes and
                // adapter attaches the start path calls need one.
                let _entered = runtime.enter();
                // When the next view size is due to be written (#842): the one
                // thing besides a poke that wakes the worker.
                let mut size_due: Option<Instant> = None;
                // What the gate evaluation last looked at, per room (#842).
                let mut seen: HashMap<String, RoomLook> = HashMap::new();
                loop {
                    let wake =
                        poke.wait(size_due.map(|t| t.saturating_duration_since(Instant::now())));
                    if wake == Wake::Closed {
                        break;
                    }
                    let Some(runner) = weak.upgrade() else { break };
                    // Test-only: a paused worker does nothing at all.
                    #[cfg(test)]
                    if runner
                        .worker_paused
                        .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        // Push the due time out so a pending size does not
                        // make the next wait return at once.
                        if size_due.is_some() {
                            size_due = Some(Instant::now() + std::time::Duration::from_millis(50));
                        }
                        continue;
                    }
                    size_due = runner.flush_sizes(Instant::now());
                    if wake == Wake::Poked {
                        runner.poked_pass(&mut seen);
                    }
                    // Don't keep the runner alive while idle.
                    drop(runner);
                }
            });
        if let Err(e) = spawned {
            tracing::error!(error = %e, "harness runner: reconcile worker did not start");
        }
    }
}

impl Drop for HarnessRunner {
    fn drop(&mut self) {
        self.poke.close();
    }
}

/// What a room's verdict depends on besides the disk: its folder, whether
/// it is archived and its stored identity.
pub(super) type RoomLook = (Option<String>, bool, Option<RepoIdentity>);

fn room_look(r: &Room) -> RoomLook {
    (r.cwd.clone(), r.archived.is_some(), r.repo_identity.clone())
}

fn wants_run(rooms: &[Room], harness_id: &str) -> bool {
    rooms
        .iter()
        .flat_map(|r| &r.harnesses)
        .find(|h| h.id == harness_id)
        .is_none_or(Harness::wants_run)
}
