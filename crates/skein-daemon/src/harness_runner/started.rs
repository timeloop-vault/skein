//! The `harness-started` event (#842): one per NEW PTY process or structured
//! session (#974) the runner starts, saying whether it resumed a stored
//! conversation, and who asked.

use skein_proto::harness_started::{
    HARNESS_STARTED_EVENT, HarnessStarted, StartInitiator, StartKind,
};

use super::gates::SpawnPlan;
use super::{EnsureRequest, HarnessRunner};
use crate::event_sink;
use crate::harness_argv::ProbeAnswer;
use crate::pty::command::PtySpawnResult;

/// What a structured start did with the stored conversation (#974): its kind,
/// and whether the stored id was dropped. `Resumed` only when the adapter was
/// asked to load the stored id and the session runs under it. Dropped only on
/// a `Missing` probe; `probe` is `None` when nothing was stored to probe.
pub(super) fn structured_start_kind(
    resume_asked: bool,
    stored: Option<&str>,
    returned: &str,
    probe: Option<ProbeAnswer>,
) -> (StartKind, bool) {
    // A defensive guard: the ids cannot differ today, because `load_session`
    // returns the id it was asked to load (the adapter's reply carries none).
    let start = if resume_asked && stored == Some(returned) {
        StartKind::Resumed
    } else {
        StartKind::Fresh
    };
    let dropped = stored.is_some() && probe == Some(ProbeAnswer::Missing);
    (start, dropped)
}

/// What the spawn did, as the event reports it.
pub(super) struct StartFacts<'a> {
    pub room_id: &'a str,
    pub harness_id: &'a str,
    /// The argv's own verdict (`SpawnArgv::start`).
    pub start: StartKind,
    pub initiator: StartInitiator,
    /// The id the record held before the spawn.
    pub session_before: Option<&'a str>,
    /// The id the argv derivation ended with (`SpawnPlan::session_id`).
    pub session_planned: Option<&'a str>,
    /// The id the record holds after the spawn.
    pub session_now: Option<&'a str>,
    /// The running tool could not see the stored id (#679).
    pub spawn_dropped: bool,
}

impl StartFacts<'_> {
    /// The payload. `start` is `Fresh` when the spawn dropped the id the argv
    /// meant to resume (it then ran a new session). `session_dropped` is true
    /// when a stored id did not carry over: dropped by the spawn, or by the
    /// derivation after a `Missing` probe.
    fn event(&self) -> HarnessStarted {
        let stored = self.session_before.is_some_and(|s| !s.trim().is_empty());
        let derivation_dropped = stored && self.session_planned.is_none();
        let start = if self.spawn_dropped && self.start == StartKind::Resumed {
            StartKind::Fresh
        } else {
            self.start
        };
        HarnessStarted {
            room_id: self.room_id.to_owned(),
            harness_id: self.harness_id.to_owned(),
            start,
            initiator: self.initiator,
            session_id: self.session_now.map(str::to_owned),
            session_dropped: self.spawn_dropped || derivation_dropped,
        }
    }
}

/// What the record and the plan said before and after a spawn.
pub(super) struct Spawned<'a> {
    pub plan: &'a SpawnPlan,
    pub session_before: Option<&'a str>,
    pub session_now: Option<&'a str>,
}

impl HarnessRunner {
    /// A new process is up: note the size a view gave it (a view's size that
    /// became the PTY's is the harness's last size; a no-view start's default
    /// or stored size is not a view's) and announce the start.
    pub(super) fn announce_spawned(
        &self,
        req: &EnsureRequest,
        room_id: &str,
        spawn: &PtySpawnResult,
        attach_id: Option<u64>,
        before: &Spawned<'_>,
    ) {
        self.note_owner_size(
            &req.harness_id,
            room_id,
            &spawn.id,
            (req.rows != 0 && req.cols != 0)
                .then_some(attach_id)
                .flatten(),
        );
        self.announce_start(&StartFacts {
            room_id,
            harness_id: &req.harness_id,
            start: before.plan.start,
            initiator: req.initiator,
            session_before: before.session_before,
            session_planned: before.plan.session_id.as_deref(),
            session_now: before.session_now,
            spawn_dropped: spawn.session_dropped,
        });
    }

    /// Log and broadcast the start. The seq is stamped by the daemon's
    /// `SeqEventSink`, which `events` is.
    pub(super) fn announce_start(&self, facts: &StartFacts<'_>) {
        let event = facts.event();
        tracing::info!(
            room = %event.room_id,
            harness = %event.harness_id,
            start = ?event.start,
            initiator = ?event.initiator,
            session = ?event.session_id,
            session_dropped = event.session_dropped,
            "harness runner: started"
        );
        if let Err(e) = event_sink::emit(&*self.events, HARNESS_STARTED_EVENT, &event) {
            tracing::warn!(error = %e, "harness runner: harness-started event not delivered");
        }
    }
}
