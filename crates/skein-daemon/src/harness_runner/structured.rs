//! Running a structured Claude harness (#937): a session with the ACP
//! adapter instead of a PTY. Same record, same spawn gate, same phase
//! machine and Claude transcript tail as a PTY claude harness; the runner
//! keeps these sessions in their own map, never in the PTY `entries`.
//!
//! Locks: the spawn gate is taken as for a PTY spawn. `StructuredState::
//! entries` is held only for map reads and writes, never across `launcher.
//! start`, `handle.stop`, a store call or a phase call. The session's `ended`
//! callback takes only `entries` (briefly), so it can run on the starting
//! thread before `start` returns without deadlocking against the gate; an end
//! that arrives before the entry exists is parked in [`Hooks::early`] and
//! delivered right after the insert.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::rooms::{Harness, Room};

use super::adapters::AttachSpec;
use super::desired::RunSpec;
use super::gates::{EnsureError, Refusal, lookup, spawn_probe};
use super::structured_seam::{
    NoPermissionSink, RealLauncher, StructuredHandle, StructuredLauncher, StructuredPermissionSink,
};
use super::{EnsureRequest, HarnessRunner, RUNNER_ORIGIN};
use crate::acp::{AcpError, PermissionOutcome};
use crate::git::{IdentityCheck, check_identity};
use crate::harness_argv::ProbeAnswer;
use crate::harness_kind::HarnessKind;
use crate::harness_phase::{ClientPhaseInput, PhaseService};
use crate::pty::command::harness_identity;
use crate::pty::structured_claude_env;
use crate::structured::adapter::ADAPTER_COMMAND;
use crate::structured::events::{PendingPermission, SessionEnd, SessionEvents};
use crate::structured::permission_seams::AnswerError;
use crate::structured::session::SessionSpec;

/// One structured session the runner started.
struct StructuredRunning {
    /// Which start made it: an `ended` of an older session must not touch it.
    seq: u64,
    room_id: String,
    handle: Arc<dyn StructuredHandle>,
    session_id: String,
    cwd: String,
    /// The review tools were wired up (the plugin dir was passed).
    injected: bool,
    started_at_ms: i64,
    /// Set once the session ended by itself; the entry stays, like a PTY
    /// harness that exited.
    ended: Option<SessionEnd>,
    /// The session's callbacks; the stop closes them (see [`Hooks::close`]).
    hooks: Arc<Hooks>,
}

/// A structured session as the runner reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructuredInfo {
    pub room_id: String,
    pub session_id: String,
    pub cwd: String,
    /// The review tools were wired up (the plugin dir was passed).
    pub injected: bool,
    pub started_at_ms: i64,
    /// How it ended by itself, if it did.
    pub ended: Option<SessionEnd>,
}

/// The runner's structured sessions and seams.
pub(super) struct StructuredState {
    entries: Mutex<HashMap<String, StructuredRunning>>,
    launcher: Mutex<Arc<dyn StructuredLauncher>>,
    sink: Mutex<Arc<dyn StructuredPermissionSink>>,
    /// The last start failure's message per harness, for the harness's view.
    failures: Mutex<HashMap<String, String>>,
    next_seq: AtomicU64,
    /// Background `stop`s in flight per harness: a start joins them, so a new
    /// session never overlaps the old adapter (same Claude session id).
    reapers: Mutex<HashMap<String, Vec<std::thread::JoinHandle<()>>>>,
}

impl StructuredState {
    pub(super) fn new(launcher: Option<Arc<dyn StructuredLauncher>>) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            launcher: Mutex::new(launcher.unwrap_or_else(|| Arc::new(RealLauncher))),
            sink: Mutex::new(Arc::new(NoPermissionSink)),
            failures: Mutex::new(HashMap::new()),
            next_seq: AtomicU64::new(1),
            reapers: Mutex::new(HashMap::new()),
        }
    }

    /// Wait for every background stop of the harness's earlier sessions.
    /// The harness's key is dropped with its handles.
    pub(super) fn join_reapers(&self, harness_id: &str) {
        let pending = self.reapers.lock().remove(harness_id).unwrap_or_default();
        for reaper in pending {
            let _ = reaper.join();
        }
    }

    /// Drop finished reapers, and the key of a harness left with none, so a
    /// harness that never restarts keeps nothing.
    pub(super) fn prune_reapers(&self) {
        let mut reapers = self.reapers.lock();
        reapers.retain(|_, list| {
            list.retain(|r| !r.is_finished());
            !list.is_empty()
        });
    }

    pub(super) fn contains(&self, harness_id: &str) -> bool {
        self.entries.lock().contains_key(harness_id)
    }

    pub(super) fn ids(&self) -> Vec<String> {
        self.entries.lock().keys().cloned().collect()
    }

    /// `(harness id, room id)` of every session that has not ended.
    pub(super) fn live(&self) -> Vec<(String, String)> {
        self.entries
            .lock()
            .iter()
            .filter(|(_, r)| r.ended.is_none() && r.handle.is_live())
            .map(|(id, r)| (id.clone(), r.room_id.clone()))
            .collect()
    }

    fn sink(&self) -> Arc<dyn StructuredPermissionSink> {
        Arc::clone(&self.sink.lock())
    }

    fn handle_of(&self, harness_id: &str) -> Option<Arc<dyn StructuredHandle>> {
        self.entries
            .lock()
            .get(harness_id)
            .map(|r| Arc::clone(&r.handle))
    }
}

/// What one session reports to, bound to the start that made it.
struct Hooks {
    state: Arc<StructuredState>,
    phase: Arc<PhaseService>,
    harness_id: String,
    seq: u64,
    /// An end that came before the entry was inserted.
    early: Mutex<Option<SessionEnd>>,
    /// True once this session is over (it ended, or the runner stopped it).
    /// Held across every call into the sink and across the end handling, so a
    /// callback of THIS session (a request its reader thread still drains
    /// after the stop, an `ended` that raced a restart) either completes
    /// before [`Hooks::close`] returns or does nothing. This is what ties a
    /// sink call to one session generation: after `close`, nothing of an old
    /// session can reach the sink, the phase or a restarted session.
    closed: Mutex<bool>,
}

impl Hooks {
    fn close(&self) {
        *self.closed.lock() = true;
    }
}

impl SessionEvents for Hooks {
    fn permission_requested(&self, permission: PendingPermission) {
        let closed = self.closed.lock();
        if !*closed {
            self.state.sink().requested(&self.harness_id, permission);
        }
    }

    fn permission_cancelled(&self, request_id: &Value) {
        let closed = self.closed.lock();
        if !*closed {
            self.state.sink().cancelled(&self.harness_id, request_id);
        }
    }

    fn prompt_finished(&self, prompt_id: u64, result: Result<String, AcpError>) {
        tracing::debug!(
            harness = %self.harness_id,
            prompt_id,
            ok = result.is_ok(),
            "structured: prompt finished"
        );
    }

    fn update(&self, tag: &str, _update: &Value) {
        tracing::debug!(harness = %self.harness_id, tag, "structured: update");
    }

    fn ended(&self, end: SessionEnd) {
        // Held to the end: a stop or restart of this harness closes the hooks
        // first, so an `ended` of an old session never marks the exit of a
        // newer one, and a close waits for one that is already reporting.
        let mut closed = self.closed.lock();
        if *closed {
            return;
        }
        let handle = {
            let mut entries = self.state.entries.lock();
            match entries.get_mut(&self.harness_id) {
                Some(run) if run.seq == self.seq => {
                    if run.ended.is_some() {
                        return;
                    }
                    run.ended = Some(end);
                    Arc::clone(&run.handle)
                }
                // Not inserted yet (it ended during `start`), or already
                // stopped or replaced by the runner: parked, and dropped
                // with these hooks unless the insert picks it up.
                _ => {
                    *self.early.lock() = Some(end);
                    return;
                }
            }
        };
        *closed = true;
        tracing::info!(
            harness = %self.harness_id,
            code = ?end.exit_code,
            reason = ?end.reason,
            "structured: session ended"
        );
        self.phase.exited(&self.harness_id, end.exit_code);
        self.state.sink().session_ended(&self.harness_id);
        // The adapter is gone or going; `stop` reaps what is left and can
        // wait on it, so not on this thread. Registered BEFORE `closed` is
        // released (lock order `closed` then `reapers`; nothing takes them the
        // other way round): a `stop_structured` that sees the close complete
        // and a following start's `join_reapers` then always find the reaper.
        reap_in_background(&self.state, &self.harness_id, handle);
        drop(closed);
    }
}

/// `handle.stop()` on its own thread. The thread is kept in `state.reapers`:
/// a start of the same harness joins it, so it waits for the old adapter to be
/// gone (the new session may resume the same Claude session id).
fn reap_in_background(
    state: &StructuredState,
    harness_id: &str,
    handle: Arc<dyn StructuredHandle>,
) {
    let spawned = std::thread::Builder::new()
        .name("skein-structured-reap".to_owned())
        .spawn(move || handle.stop());
    match spawned {
        Ok(reaper) => {
            let mut reapers = state.reapers.lock();
            reapers.retain(|_, list| {
                list.retain(|r| !r.is_finished());
                !list.is_empty()
            });
            reapers
                .entry(harness_id.to_owned())
                .or_default()
                .push(reaper);
        }
        Err(e) => {
            tracing::warn!(harness = %harness_id, error = %e, "structured: could not start the reaper thread");
        }
    }
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

impl HarnessRunner {
    /// Bind where permission dialogs go (the next step); replaces the no-op.
    pub fn set_structured_permission_sink(&self, sink: Arc<dyn StructuredPermissionSink>) {
        *self.structured.sink.lock() = sink;
    }

    /// Answer a structured session's pending permission request.
    ///
    /// # Errors
    /// No session, the request is not pending, or the connection is closed.
    pub fn structured_answer(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AnswerError> {
        let handle = self.structured.handle_of(harness_id).ok_or_else(|| {
            AnswerError::Failed("no structured session for this harness".to_owned())
        })?;
        handle
            .answer_permission(request_id, outcome)
            .map_err(|e| match e {
                AcpError::NotPending => AnswerError::NotPending,
                other => AnswerError::Failed(other.to_string()),
            })
    }

    /// Ask a structured session to stop the current turn.
    ///
    /// # Errors
    /// No session, or the connection is closed.
    pub fn structured_cancel_turn(&self, harness_id: &str) -> Result<(), String> {
        let handle = self
            .structured
            .handle_of(harness_id)
            .ok_or_else(|| "no structured session for this harness".to_owned())?;
        handle.cancel_turn().map_err(|e| e.to_string())
    }

    /// The harness has a structured session that has not ended.
    #[must_use]
    pub fn structured_live(&self, harness_id: &str) -> bool {
        let handle = {
            let entries = self.structured.entries.lock();
            entries
                .get(harness_id)
                .filter(|r| r.ended.is_none())
                .map(|r| Arc::clone(&r.handle))
        };
        handle.is_some_and(|h| h.is_live())
    }

    /// What the runner knows of the harness's structured session.
    #[must_use]
    pub fn structured_info(&self, harness_id: &str) -> Option<StructuredInfo> {
        self.structured
            .entries
            .lock()
            .get(harness_id)
            .map(|r| StructuredInfo {
                room_id: r.room_id.clone(),
                session_id: r.session_id.clone(),
                cwd: r.cwd.clone(),
                injected: r.injected,
                started_at_ms: r.started_at_ms,
                ended: r.ended,
            })
    }

    /// The message of the harness's last failed structured start, until it
    /// starts or is stopped.
    #[must_use]
    pub fn structured_start_error(&self, harness_id: &str) -> Option<String> {
        self.structured.failures.lock().get(harness_id).cloned()
    }

    /// Is the stored record of `harness_id` structured?
    pub(super) fn is_structured_record(&self, harness_id: &str) -> bool {
        self.store
            .find_harness(harness_id)
            .is_some_and(|(_, h)| h.is_structured())
    }

    /// `ensure_running` for a structured record, under the spawn gate. A view
    /// asking for a terminal gets the `structured` refusal whether the
    /// session was already running or has just been started; a start that
    /// failed is `spawn_failed` with the user message. Never spawns a PTY, and
    /// ignores `launch`, `run_shell`, `expect_cmd` and `expect_launch`.
    pub(super) fn ensure_structured(&self, req: &EnsureRequest) -> EnsureError {
        let rooms = self.store.rooms();
        let (room, harness, kind) = match lookup(&rooms, &req.room_id, &req.harness_id) {
            Ok(found) => found,
            Err(refusal) => return EnsureError::Refused(refusal),
        };
        if !harness.wants_run() {
            return EnsureError::Refused(Refusal::Stopped);
        }
        if kind != HarnessKind::Claude {
            return EnsureError::Refused(Refusal::NoPty);
        }
        let id = &req.harness_id;
        let spec = RunSpec::of(harness);
        let spec_changed = self
            .applied
            .lock()
            .get(id)
            .is_some_and(|applied| *applied != spec);
        let present = self.structured.contains(id);
        if present && !req.restart && !spec_changed {
            self.applied.lock().entry(id.clone()).or_insert(spec);
            return EnsureError::Refused(Refusal::Structured);
        }
        if present || self.entries.lock().contains_key(id) {
            // A restart, or the PTY of a harness switched to structured. The
            // phase record is kept for the new session to replace.
            self.stop_process(id, false);
        }
        // The attempt counts whether it starts, is refused or fails.
        self.applied.lock().insert(id.clone(), spec);
        match self.start_structured(room, harness, req.env_profile.as_deref()) {
            Ok(()) => EnsureError::Refused(Refusal::Structured),
            Err(e) => e,
        }
    }

    /// Start the session of a structured claude harness from its record.
    fn start_structured(
        &self,
        room: &Room,
        harness: &Harness,
        request_profile: Option<&str>,
    ) -> Result<(), EnsureError> {
        let id = harness.id.as_str();
        let room_id = room.id.as_str();
        let refused = |refusal| {
            // The old session (if any) is already stopped, and its phase
            // record was kept for a start that is not coming.
            self.phase.forget(id);
            EnsureError::Refused(refusal)
        };
        let cwd = harness
            .cwd
            .clone()
            .or_else(|| room.cwd.clone())
            .filter(|c| Path::new(c).is_dir())
            .ok_or_else(|| refused(Refusal::FolderMissing))?;
        let repo_dir = room.cwd.as_deref().unwrap_or(&cwd);
        if check_identity(room.repo_identity.as_ref(), Path::new(repo_dir))
            == IdentityCheck::Mismatch
        {
            return Err(refused(Refusal::RepoMismatch));
        }
        // The same probe a PTY claude spawn resolves `--resume` with. A new
        // session gets no id of ours: the adapter picks it.
        let stored = harness.session_id.clone().filter(|s| !blank(s));
        let resume = stored.clone().filter(|_| {
            let probe = Arc::clone(&self.session_probe.lock());
            spawn_probe(harness, &*probe) == ProbeAnswer::Exists
        });

        let settings = self.spawn_env.snapshot();
        let identity = harness_identity(&self.endpoint, &self.db, room_id, id);
        let env = structured_claude_env(
            ADAPTER_COMMAND,
            &settings,
            identity.as_ref(),
            Some(&self.harness_config),
            request_profile.or(harness.env_profile.as_deref()),
        );
        let launcher = Arc::clone(&self.structured.launcher.lock());
        let programs = match launcher.resolve(&settings, &env.env) {
            Ok(programs) => programs,
            Err(message) => return Err(self.structured_failed(id, room_id, &message)),
        };
        let injected = env.plugin_dir.is_some();
        let spec = SessionSpec {
            harness_id: id.to_owned(),
            room_id: room_id.to_owned(),
            cwd: PathBuf::from(&cwd),
            resume,
            env: env.env,
            plugin_dir: env.plugin_dir,
            // The value `with_agent` passes as `--agent`; blank is none.
            agent: harness.agent.clone().filter(|a| !blank(a)),
            adapter_program: programs.adapter,
            claude_program: programs.claude,
            priority: settings.child_priority(),
        };
        let seq = self.structured.next_seq.fetch_add(1, Ordering::SeqCst);
        let hooks = Arc::new(Hooks {
            state: Arc::clone(&self.structured),
            phase: Arc::clone(&self.phase),
            harness_id: id.to_owned(),
            seq,
            early: Mutex::new(None),
            closed: Mutex::new(false),
        });
        // Under the spawn gate: an earlier session's background stop (the
        // reconcile's, or an adapter crash's) must be done before this one
        // may resume the same Claude session id.
        self.structured.join_reapers(id);
        self.pause_point("before_structured_start");
        let started_at_ms = crate::review::now_ms();
        let handle: Arc<dyn StructuredHandle> =
            match launcher.start(&spec, Arc::clone(&hooks) as Arc<dyn SessionEvents>) {
                Ok(handle) => Arc::from(handle),
                Err(e) => return Err(self.structured_failed(id, room_id, &e.user_message())),
            };
        let session_id = handle.session_id();
        self.structured.failures.lock().remove(id);

        // The adapter's own id, written the way a PTY spawn's is: field-level,
        // and only over the value this start read.
        if stored.as_deref() != Some(session_id.as_str()) {
            self.write_back_session(room_id, id, harness.session_id.as_deref(), &session_id);
        }
        self.phase.spawned(id, room_id, injected);
        self.structured.entries.lock().insert(
            id.to_owned(),
            StructuredRunning {
                seq,
                room_id: room_id.to_owned(),
                handle,
                session_id: session_id.clone(),
                cwd: cwd.clone(),
                injected,
                started_at_ms,
                ended: None,
                hooks: Arc::clone(&hooks),
            },
        );
        self.attach_structured_adapters(id, room_id, &cwd, &session_id);
        // The session answered its handshake: the same fact the SessionStart
        // hook reports for a PTY claude, and what the gate needs to see.
        self.phase.client_input(id, ClientPhaseInput::LaunchSignal);
        if let Some(end) = hooks.early.lock().take() {
            hooks.ended(end);
        }

        // The records may have changed while the start ran; `reconcile` ran
        // then, but found no entry yet.
        let rooms = self.store.rooms();
        let refusal = match lookup(&rooms, room_id, id) {
            Err(refusal) => Some(refusal),
            Ok((_, h, _)) if !h.wants_run() => Some(Refusal::Stopped),
            Ok(_) if self.is_shutting_down() => Some(Refusal::ShuttingDown),
            Ok(_) => None,
        };
        if let Some(refusal) = refusal {
            self.stop_process(id, true);
            self.applied.lock().remove(id);
            return Err(EnsureError::Refused(refusal));
        }
        Ok(())
    }

    /// One `warn` with the user message (no paths, no environment values), the
    /// phase reads exited, and the reconcile does not retry (the attempt is
    /// recorded in `applied`): only a spec change or a client's ensure does.
    fn structured_failed(&self, id: &str, room_id: &str, message: &str) -> EnsureError {
        tracing::warn!(harness = %id, message, "structured: the session did not start");
        self.structured
            .failures
            .lock()
            .insert(id.to_owned(), message.to_owned());
        self.phase.start_failed(id, room_id);
        EnsureError::SpawnFailed(message.to_owned())
    }

    fn write_back_session(&self, room_id: &str, id: &str, before: Option<&str>, now: &str) {
        let mut kept_newer = false;
        let result = self.store.edit_harness(RUNNER_ORIGIN, room_id, id, |h| {
            if h.session_id.as_deref() == before {
                h.session_id = Some(now.to_owned());
            } else {
                kept_newer = true;
            }
        });
        if kept_newer {
            tracing::info!(
                harness = id,
                "harness runner: a newer session id was recorded during the start; kept it"
            );
        }
        if let Err(e) = result {
            tracing::warn!(harness = id, error = %e, "harness runner: recording the structured session id failed");
        }
    }

    /// The Claude transcript tail, the same attach a PTY claude spawn makes.
    fn attach_structured_adapters(&self, id: &str, room_id: &str, cwd: &str, session_id: &str) {
        self.adapters.attach(&AttachSpec {
            harness_id: id,
            room_id,
            kind: HarnessKind::Claude,
            cwd,
            session_id: Some(session_id),
            opencode_port: None,
            sidecar_generation: None,
            program: Some("claude"),
            hermes_profile: None,
            hermes_hooks: false,
            fresh_process: true,
            runs_tool: true,
        });
    }

    /// Remove the session's entry and end it. `background`: the observer
    /// thread (a client's write) must not wait for `stop`, so it goes to a
    /// thread that takes the spawn gate first. The caller does the phase
    /// and adapter cleanup. Returns whether there was a session.
    pub(super) fn stop_structured(&self, harness_id: &str, background: bool) -> bool {
        // A start failure's message is void once the harness is stopped, with
        // or without a session.
        self.structured.failures.lock().remove(harness_id);
        let Some(run) = self.structured.entries.lock().remove(harness_id) else {
            return false;
        };
        // Close first: nothing the old reader thread still delivers (a
        // buffered permission request) reaches the sink after this returns,
        // so the `session_ended` below clears everything, once and for good,
        // and a restart's new session never sees an old one's dialog. A second
        // `session_ended` after `stop` would be wrong in the background case:
        // it could wipe the NEW session's dialogs.
        run.hooks.close();
        self.structured.sink().session_ended(harness_id);
        if background {
            reap_in_background(&self.structured, harness_id, run.handle);
        } else {
            run.handle.stop();
        }
        true
    }

    /// A session left from before a switch back to the PTY front end ends, its
    /// start failure is forgotten and any background stop of the harness is
    /// waited for. The phase record is kept for the spawn to replace.
    pub(super) fn end_structured_leftover(&self, harness_id: &str) {
        if self.structured.contains(harness_id) {
            self.stop_process(harness_id, false);
        }
        self.structured.failures.lock().remove(harness_id);
        self.structured.join_reapers(harness_id);
    }

    /// Sessions whose harness the records no longer want running.
    pub(super) fn structured_unwanted(&self, unwanted: impl Fn(&str) -> bool) -> Vec<String> {
        self.structured
            .ids()
            .into_iter()
            .filter(|id| unwanted(id))
            .collect()
    }
}

impl crate::prompt_delivery::StructuredPort for HarnessRunner {
    fn live(&self, harness_id: &str) -> bool {
        self.structured_live(harness_id)
    }

    fn send_prompt(&self, harness_id: &str, text: &str) -> bool {
        if !self.structured_live(harness_id) {
            return false;
        }
        let Some(handle) = self.structured.handle_of(harness_id) else {
            return false;
        };
        handle.send_prompt(text).is_ok()
    }
}

#[cfg(test)]
impl HarnessRunner {
    /// Test-only: replace the structured launcher.
    pub(super) fn set_structured_launcher(&self, launcher: Arc<dyn StructuredLauncher>) {
        *self.structured.launcher.lock() = launcher;
    }
}
