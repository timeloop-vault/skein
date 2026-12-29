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
//! delivered right after the insert. The callbacks are in `structured_hooks.rs`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::harness_update::{ContentBlock, HarnessUpdate, MessageChunk};
use skein_proto::request::PromptImage;
use skein_proto::rooms::{Harness, Room};

use super::adapters::AttachSpec;
use super::desired::RunSpec;
use super::gates::{EnsureError, Refusal, lookup, spawn_probe};
use super::started::{StartFacts, structured_start_kind};
use super::structured_hooks::{Hooks, reap_in_background};
use super::structured_options::{overlay_update, reapply, start_defaults};
use super::structured_seam::{
    FolderInspect, NoPermissionSink, NoQuestionSink, RealLauncher, StructuredHandle,
    StructuredLauncher, StructuredPermissionSink, StructuredQuestionSink, TrustCheck,
};
use super::structured_trust::structured_cwd;
use super::{EnsureRequest, HarnessRunner, RUNNER_ORIGIN};
use crate::acp::{AcpError, ElicitationOutcome, PermissionOutcome, has_text_block};
use crate::git::{IdentityCheck, check_identity};
use crate::harness_argv::ProbeAnswer;
use crate::harness_kind::HarnessKind;
use crate::harness_phase::ClientPhaseInput;
use crate::prompt_delivery::images::decoded_len;
use crate::structured::agent_gone::{is_agent_gone, log_fields};
use crate::structured::brings::inspect_folder;
use crate::structured::events::{SessionEnd, SessionEvents};
use crate::structured::permission_seams::AnswerError;
use crate::structured::session::SessionSpec;
use crate::structured::stream::StructuredStream;
use crate::structured::trust::session_folder_trust;

/// A structured start slower than this logs a warning (#956).
const SLOW_START_MS: u128 = 10_000;

/// One structured session the runner started.
pub(super) struct StructuredRunning {
    /// Which start made it: an `ended` of an older session must not touch it.
    pub(super) seq: u64,
    pub(super) room_id: String,
    pub(super) handle: Arc<dyn StructuredHandle>,
    session_id: String,
    cwd: String,
    /// The review tools were wired up (the plugin dir was passed).
    injected: bool,
    started_at_ms: i64,
    /// Set once the session ended by itself; the entry stays, like a PTY
    /// harness that exited.
    pub(super) ended: Option<SessionEnd>,
    /// The saved options' values as the start reply listed them (#963).
    pub(super) start_defaults: BTreeMap<String, String>,
    /// Held by one option pick at a time, over its adapter call, record write
    /// and publish. A start or stop never takes it.
    pub(super) pick: Arc<Mutex<()>>,
    /// The session's callbacks; the stop closes them (see [`Hooks::close`]).
    /// They hold what the adapter confirmed (#963).
    pub(super) hooks: Arc<Hooks>,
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
    pub(super) entries: Mutex<HashMap<String, StructuredRunning>>,
    launcher: Mutex<Arc<dyn StructuredLauncher>>,
    /// Asked before every start (#1094).
    pub(super) trust: Mutex<TrustCheck>,
    /// Reads what an untrusted folder would bring (#1120). A seam because it
    /// walks up to the filesystem root, and a test must stop at its temp dir.
    pub(super) inspect: Mutex<FolderInspect>,
    sink: Mutex<Arc<dyn StructuredPermissionSink>>,
    questions: Mutex<Arc<dyn StructuredQuestionSink>>,
    /// Where the session's updates go for attached clients (#938).
    stream: Mutex<Arc<StructuredStream>>,
    /// The last start failure's message per harness, for the harness's view.
    failures: Mutex<HashMap<String, String>>,
    next_seq: AtomicU64,
    /// Background `stop`s in flight per harness: a start joins them, so a new
    /// session never overlaps the old adapter (same Claude session id).
    pub(super) reapers: Mutex<HashMap<String, Vec<std::thread::JoinHandle<()>>>>,
}

impl StructuredState {
    pub(super) fn new(launcher: Option<Arc<dyn StructuredLauncher>>) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            launcher: Mutex::new(launcher.unwrap_or_else(|| Arc::new(RealLauncher))),
            trust: Mutex::new(Arc::new(session_folder_trust)),
            inspect: Mutex::new(Arc::new(inspect_folder)),
            sink: Mutex::new(Arc::new(NoPermissionSink)),
            questions: Mutex::new(Arc::new(NoQuestionSink)),
            stream: Mutex::new(Arc::new(StructuredStream::new())),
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

    pub(super) fn sink(&self) -> Arc<dyn StructuredPermissionSink> {
        Arc::clone(&self.sink.lock())
    }

    pub(super) fn questions(&self) -> Arc<dyn StructuredQuestionSink> {
        Arc::clone(&self.questions.lock())
    }

    /// The session is gone: drop its questions and permission dialogs.
    /// Questions first, so the phase never re-opens for one of them when the
    /// last permission dialog goes.
    pub(super) fn void_dialogs(&self, harness_id: &str) {
        self.questions().session_ended(harness_id);
        self.sink().session_ended(harness_id);
    }

    pub(super) fn stream(&self) -> Arc<StructuredStream> {
        Arc::clone(&self.stream.lock())
    }

    pub(super) fn handle_of(&self, harness_id: &str) -> Option<Arc<dyn StructuredHandle>> {
        self.entries
            .lock()
            .get(harness_id)
            .map(|r| Arc::clone(&r.handle))
    }
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

impl HarnessRunner {
    /// Bind the structured update stream (#938); replaces the runner's own.
    pub fn set_structured_stream(&self, stream: Arc<StructuredStream>) {
        *self.structured.stream.lock() = stream;
    }

    /// Bind where permission dialogs go (the next step); replaces the no-op.
    pub fn set_structured_permission_sink(&self, sink: Arc<dyn StructuredPermissionSink>) {
        *self.structured.sink.lock() = sink;
    }

    /// Bind where questions go (#1169); replaces the no-op.
    pub fn set_structured_question_sink(&self, sink: Arc<dyn StructuredQuestionSink>) {
        *self.structured.questions.lock() = sink;
    }

    /// Answer a structured session's pending elicitation.
    ///
    /// # Errors
    /// As [`structured_answer`](Self::structured_answer).
    pub fn structured_answer_elicitation(
        &self,
        harness_id: &str,
        request_id: &Value,
        outcome: &ElicitationOutcome,
    ) -> Result<(), AnswerError> {
        let handle = self.structured.handle_of(harness_id).ok_or_else(|| {
            AnswerError::Failed("no structured session for this harness".to_owned())
        })?;
        handle
            .answer_elicitation(request_id, outcome)
            .map_err(|e| match e {
                AcpError::NotPending => AnswerError::NotPending,
                other => AnswerError::Failed(other.to_string()),
            })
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

    /// Ask a structured session to stop the current turn, and close its open
    /// questions. The adapter withdraws them too (`$/cancel_request`), but
    /// Skein replies `cancel` itself so the store never depends on that.
    ///
    /// # Errors
    /// No session, or the connection is closed.
    pub fn structured_cancel_turn(&self, harness_id: &str) -> Result<(), String> {
        let handle = self
            .structured
            .handle_of(harness_id)
            .ok_or_else(|| "no structured session for this harness".to_owned())?;
        handle.cancel_turn().map_err(|e| e.to_string())?;
        self.structured.questions().turn_cancelled(harness_id);
        Ok(())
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
    /// ignores `launch`, `expect_cmd` and `expect_launch`.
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
            let stop_began = Instant::now();
            self.stop_process(id, false);
            tracing::info!(
                harness = %id,
                stop_old_session_ms = stop_began.elapsed().as_millis(),
                "structured: the old session stopped"
            );
        }
        // The attempt counts whether it starts, is refused or fails.
        self.applied.lock().insert(id.clone(), spec);
        match self.start_structured(room, harness, req) {
            Ok(()) => EnsureError::Refused(Refusal::Structured),
            Err(e) => e,
        }
    }

    /// [`start_structured_timed`](Self::start_structured_timed) with one
    /// summary line (and a warning when slow) whatever the outcome (#956).
    fn start_structured(
        &self,
        room: &Room,
        harness: &Harness,
        req: &EnsureRequest,
    ) -> Result<(), EnsureError> {
        let id = harness.id.as_str();
        // Spans of the steps this function owns; the resolve, adapter spawn and
        // handshake lines are logged where they happen, inside this span.
        let _span = tracing::info_span!("structured_start", harness = %id).entered();
        let began = Instant::now();
        let mut phases: Vec<(&'static str, u128)> = Vec::new();
        let result = self.start_structured_timed(room, harness, req, &mut phases);
        let total_ms = began.elapsed().as_millis();
        let summary = phases
            .iter()
            .map(|(name, ms)| format!("{name}={ms}"))
            .collect::<Vec<_>>()
            .join(" ");
        tracing::info!(
            harness = %id,
            total_ms,
            ok = result.is_ok(),
            phases = %summary,
            "structured: start finished"
        );
        if total_ms > SLOW_START_MS {
            let slowest = phases
                .iter()
                .max_by_key(|(_, ms)| *ms)
                .map_or("none", |(n, _)| *n);
            tracing::warn!(
                harness = %id,
                total_ms,
                slowest_phase = slowest,
                "structured: slow start"
            );
        }
        result
    }

    /// Start the session of a structured claude harness from its record.
    fn start_structured_timed(
        &self,
        room: &Room,
        harness: &Harness,
        req: &EnsureRequest,
        phases: &mut Vec<(&'static str, u128)>,
    ) -> Result<(), EnsureError> {
        let id = harness.id.as_str();
        let room_id = room.id.as_str();
        let refused = |refusal| {
            // The old session (if any) is already stopped, and its phase
            // record was kept for a start that is not coming.
            self.phase.forget(id);
            self.note_gate_refusal(room, harness, refusal);
            EnsureError::Refused(refusal)
        };
        let cwd = structured_cwd(room, harness).ok_or_else(|| refused(Refusal::FolderMissing))?;
        let repo_dir = room.cwd.as_deref().unwrap_or(&cwd);
        if check_identity(room.repo_identity.as_ref(), Path::new(repo_dir))
            == IdentityCheck::Mismatch
        {
            return Err(refused(Refusal::RepoMismatch));
        }
        // The same probe a PTY claude spawn resolves `--resume` with, but only
        // `Missing` opens a new session here: its id is written over the
        // stored one, so on `Unknown` the stored id is loaded, and a refused
        // load fails the start. A new session gets no id of ours: the adapter
        // picks it.
        let probe_began = Instant::now();
        let stored = harness.session_id.clone().filter(|s| !blank(s));
        let probed = stored.as_ref().map(|_| {
            let probe = Arc::clone(&self.session_probe.lock());
            spawn_probe(harness, &*probe)
        });
        let resume = stored
            .clone()
            .filter(|_| probed != Some(ProbeAnswer::Missing));
        let resume_asked = resume.is_some();
        phases.push(("resume_probe", probe_began.elapsed().as_millis()));

        let settings = self.spawn_env.snapshot();
        let env =
            self.structured_spawn_env(&settings, room_id, harness, req.env_profile.as_deref());
        // #1094: a session opened this way shows no trust dialog, yet runs
        // the folder's hooks, env and MCP servers. Before anything runs the
        // adapter (`resolve` already does), new session and resume alike.
        let trust_began = Instant::now();
        let trust = Arc::clone(&self.structured.trust.lock());
        let verdict = trust(Path::new(&cwd), &env.env);
        // Skein's own record (#1120) is as good as Claude's.
        let refusal = verdict
            .refusal()
            .filter(|_| !self.skein_trusts_or_false(Path::new(&cwd)));
        phases.push(("folder_trust", trust_began.elapsed().as_millis()));
        if let Some((kind, message)) = refusal {
            tracing::info!(harness = %id, verdict = kind, "structured: start refused, folder trust");
            return Err(self.record_start_failure(id, room_id, &message, verdict.code()));
        }
        let launcher = Arc::clone(&self.structured.launcher.lock());
        let resolve_began = Instant::now();
        let resolved = launcher.resolve(&settings, &env.env);
        phases.push(("resolve", resolve_began.elapsed().as_millis()));
        let programs = match resolved {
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
            room_id: room_id.to_owned(),
            seq,
            early: Mutex::new(None),
            closed: Mutex::new(false),
            open_turns: Mutex::new(0),
            confirmed: Mutex::new(BTreeMap::new()),
        });
        // Under the spawn gate: an earlier session's background stop (the
        // reconcile's, or an adapter crash's) must be done before this one
        // may resume the same Claude session id.
        let reapers_began = Instant::now();
        self.structured.join_reapers(id);
        phases.push(("join_reapers", reapers_began.elapsed().as_millis()));
        self.pause_point("before_structured_start");
        let started_at_ms = crate::review::now_ms();
        // Before the adapter runs: what it sends before the session id is
        // known is held, not lost.
        self.structured.stream().session_starting(id);
        let launch_began = Instant::now();
        let started = launcher.start(&spec, Arc::clone(&hooks) as Arc<dyn SessionEvents>);
        // Adapter spawn plus handshake; the split is logged by the session.
        phases.push(("session_start", launch_began.elapsed().as_millis()));
        let handle: Arc<dyn StructuredHandle> = match started {
            Ok(handle) => Arc::from(handle),
            Err(e) => {
                // Close first: the killed adapter's pipe may still drain
                // updates, which must not be logged after the failure item.
                hooks.close();
                // No dialog may outlive a start that failed.
                self.structured.void_dialogs(id);
                return Err(self.structured_failed(id, room_id, &e.user_message()));
            }
        };
        let session_id = handle.session_id();
        self.structured.failures.lock().remove(id);

        // The adapter's own id, written the way a PTY spawn's is: field-level,
        // and only over the value this start read.
        if stored.as_deref() != Some(session_id.as_str()) {
            self.write_back_session(room_id, id, harness.session_id.as_deref(), &session_id);
        }
        // #963: the saved options go to the new session before its first
        // snapshot; none of it can fail the start.
        let initial = handle.initial_config_options();
        let defaults = start_defaults(&initial);
        // Read now, not from the start's snapshot: a pick may have been saved
        // while the adapter was starting.
        let saved = self
            .store
            .find_harness(id)
            .map(|(_, h)| h.session_options)
            .unwrap_or_default();
        let applied = reapply(initial, &saved, |config_id, value| {
            handle.set_config_option(config_id, value)
        });
        if let Some((config_id, e)) = &applied.unanswered {
            let (error, code) = log_fields(e);
            tracing::warn!(harness = %id, config_id, error, code, "structured: a saved session option was not set");
        }
        self.forget_dropped_options(room_id, id, &saved, &applied.dropped);
        self.phase.spawned(id, room_id, injected);
        // Set before the updates held by the start are flushed, which get the
        // same overlay as the later ones.
        hooks.confirmed.lock().clone_from(&applied.confirmed);
        // Before the insert, and so before a parked early end is delivered.
        let stream = self.structured.stream();
        stream.session_started_overlaid(id, &session_id, applied.options.clone(), |update| {
            overlay_update(update, &applied.confirmed);
        });
        for dropped in &applied.dropped {
            let current = applied
                .options
                .iter()
                .find(|o| o.id == dropped.config_id)
                .map(|o| o.current_value.as_str());
            stream.option_dropped(id, dropped.config_id, &dropped.value, current);
        }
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
                start_defaults: defaults,
                pick: Arc::default(),
            },
        );
        let attach_began = Instant::now();
        self.attach_structured_adapters(id, room_id, &cwd, &session_id);
        phases.push(("attach_adapters", attach_began.elapsed().as_millis()));
        // The session answered its handshake: the same fact the SessionStart
        // hook reports for a PTY claude, and what the gate needs to see.
        self.phase
            .client_input(id, None, ClientPhaseInput::LaunchSignal);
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
        let (start, dropped) =
            structured_start_kind(resume_asked, stored.as_deref(), &session_id, probed);
        self.announce_start(&StartFacts {
            room_id,
            harness_id: id,
            start,
            initiator: req.initiator,
            session_before: stored.as_deref(),
            session_planned: (!dropped).then_some(session_id.as_str()),
            session_now: Some(&session_id),
            spawn_dropped: false,
        });
        Ok(())
    }

    /// One `warn` with the user message (no paths, no environment values), the
    /// phase reads exited, and the reconcile does not retry (the attempt is
    /// recorded in `applied`): only a spec change or a client's ensure does.
    /// The same message goes to the update stream, which discards whatever the
    /// failed start had sent (#964).
    fn structured_failed(&self, id: &str, room_id: &str, message: &str) -> EnsureError {
        tracing::warn!(harness = %id, message, "structured: the session did not start");
        self.record_start_failure(id, room_id, message, None)
    }

    /// [`structured_failed`](Self::structured_failed) without its log line,
    /// for a message that names a file the log should not.
    fn record_start_failure(
        &self,
        id: &str,
        room_id: &str,
        message: &str,
        code: Option<&str>,
    ) -> EnsureError {
        self.structured
            .failures
            .lock()
            .insert(id.to_owned(), message.to_owned());
        self.phase.start_failed(id, room_id);
        self.structured.stream().start_failed(id, message, code);
        // The harness may have been removed while the start ran, and its stream
        // forgotten: the publish must not leave a new one behind.
        self.forget_unwanted_streams();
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
        // so the `void_dialogs` below clears everything, once and for good,
        // and a restart's new session never sees an old one's dialog. A second
        // `void_dialogs` after `stop` would be wrong in the background case:
        // it could wipe the NEW session's dialogs.
        run.hooks.close();
        self.structured.void_dialogs(harness_id);
        if run.ended.is_none() {
            // A session that ended by itself reported its own end.
            self.structured
                .stream()
                .session_ended(harness_id, "stopped");
        }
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
        // Switched back to the PTY front end: no structured session to show.
        self.structured.stream().forget(harness_id);
    }

    /// Forget the update stream of every harness the records no longer have
    /// (removed, or its room archived). The records are read here, after the
    /// stream's ids are listed and with no stream lock held, so a harness added
    /// or unarchived since a caller's snapshot keeps its stream.
    pub(super) fn forget_unwanted_streams(&self) {
        let stream = self.structured.stream();
        let ids = stream.ids();
        let rooms = self.store.rooms();
        for id in ids
            .into_iter()
            .filter(|id| !super::gates::wanted(&rooms, id))
        {
            stream.forget(&id);
        }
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

/// The user's message as the stream shows it: the text, then each image
/// without its data (#1170). The chunks share one (absent) message id, so a
/// client joins them into one message.
fn user_echo(text: &str, images: &[PromptImage]) -> Vec<HarnessUpdate> {
    let text = has_text_block(text, images).then(|| ContentBlock::Text {
        text: text.to_owned(),
    });
    let images = images.iter().map(|i| ContentBlock::Image {
        data: String::new(),
        mime_type: i.mime_type.clone(),
        uri: None,
        size: Some(decoded_len(&i.data)),
    });
    text.into_iter()
        .chain(images)
        .map(|content| {
            HarnessUpdate::UserMessageChunk(MessageChunk {
                content,
                message_id: None,
                parent_tool_call_id: None,
            })
        })
        .collect()
}

impl crate::prompt_delivery::StructuredPort for HarnessRunner {
    fn live(&self, harness_id: &str) -> bool {
        self.structured_live(harness_id)
    }

    fn send_prompt(&self, harness_id: &str, text: &str, images: Vec<PromptImage>) -> bool {
        if !self.structured_live(harness_id) {
            return false;
        }
        // Both of the same start.
        let Some((handle, hooks)) = self
            .structured
            .entries
            .lock()
            .get(harness_id)
            .map(|r| (Arc::clone(&r.handle), Arc::clone(&r.hooks)))
        else {
            return false;
        };
        // The adapter does not echo a prompt back as an update; published
        // first, so the agent's first update can never precede it.
        if !hooks.open_turn(user_echo(text, &images)) {
            return false;
        }
        if let Err(e) = handle.send_prompt(text, images) {
            let (error, code) = log_fields(&e);
            tracing::warn!(
                harness = %harness_id,
                error,
                code,
                agent_gone = is_agent_gone(&e),
                "structured: prompt failed"
            );
            hooks.turn_unsent();
            return false;
        }
        true
    }
}

#[cfg(test)]
impl HarnessRunner {
    /// Test-only: replace the structured launcher.
    pub(super) fn set_structured_launcher(&self, launcher: Arc<dyn StructuredLauncher>) {
        *self.structured.launcher.lock() = launcher;
    }

    /// Test-only: replace the folder trust check.
    pub(super) fn set_folder_trust(&self, check: TrustCheck) {
        *self.structured.trust.lock() = check;
    }

    /// Test-only: the folder inspection reads nothing above `ceiling` (resolved).
    pub(crate) fn set_inspection_ceiling(&self, ceiling: PathBuf) {
        *self.structured.inspect.lock() = Arc::new(move |cwd, repo_root, main_root| {
            crate::structured::brings::inspect_folder_below(
                cwd,
                repo_root,
                main_root,
                Some(&ceiling),
            )
        });
    }
}
