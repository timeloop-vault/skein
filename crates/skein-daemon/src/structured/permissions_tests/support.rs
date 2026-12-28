//! Shared fakes and builders for the `StructuredPermissions` tests (#937).

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use parking_lot::Mutex;
use serde_json::Value;
use skein_proto::structured::PendingDialog;

use super::super::dialog_phase::DialogPhase;
use super::super::events::PendingPermission;
use super::super::permission_seams::{
    AnswerError, ResolvedSubagent, STRUCTURED_PERMISSIONS_EVENT, SessionRef, StructuredBackend,
    SubagentLookup,
};
use super::super::permissions::{PermissionError, PermissionsDeps, StructuredPermissions};
use crate::acp::PermissionOutcome;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_phase::stream::HARNESS_PHASE_EVENT;
use crate::harness_phase::test_support::RecordingSink;
use crate::harness_phase::{ActivityPhase, PhaseService};
use crate::harness_runner::StructuredPermissionSink;

pub(super) const H: &str = "h1";
pub(super) const ROOM: &str = "room-1";
pub(super) const T0: i64 = 1_000_000;

pub(super) struct FakeBackend {
    pub(super) session: Mutex<Option<SessionRef>>,
    pub(super) live: AtomicBool,
    pub(super) fail: Mutex<Option<String>>,
    /// The connection says the request is no longer pending (a race lost).
    pub(super) not_pending: AtomicBool,
    pub(super) answers: Mutex<Vec<(Value, PermissionOutcome)>>,
}

impl StructuredBackend for FakeBackend {
    fn session(&self, _harness_id: &str) -> Option<SessionRef> {
        self.session.lock().clone()
    }

    fn is_live(&self, _harness_id: &str) -> bool {
        self.live.load(Ordering::SeqCst)
    }

    fn answer(
        &self,
        _harness_id: &str,
        request_id: &Value,
        outcome: &PermissionOutcome,
    ) -> Result<(), AnswerError> {
        if let Some(why) = self.fail.lock().clone() {
            return Err(why.into());
        }
        if self.not_pending.load(Ordering::SeqCst) {
            return Err(AnswerError::NotPending);
        }
        self.answers
            .lock()
            .push((request_id.clone(), outcome.clone()));
        Ok(())
    }
}

/// Resolves a subagent from a table keyed by the parent tool use id.
#[derive(Default)]
pub(super) struct MapSubagents(pub(super) Mutex<HashMap<String, ResolvedSubagent>>);

impl MapSubagents {
    pub(super) fn add(&self, tool_use_id: &str, agent_id: &str, agent_type: &str) {
        self.0.lock().insert(
            tool_use_id.to_owned(),
            ResolvedSubagent {
                agent_id: agent_id.to_owned(),
                agent_type: Some(agent_type.to_owned()),
            },
        );
    }
}

impl SubagentLookup for MapSubagents {
    fn find(&self, _session: &SessionRef, tool_use_id: &str) -> Option<ResolvedSubagent> {
        self.0.lock().get(tool_use_id).cloned()
    }
}

pub(super) struct Fx {
    pub(super) perms: Arc<StructuredPermissions>,
    pub(super) phase: Arc<PhaseService>,
    pub(super) backend: Arc<FakeBackend>,
    pub(super) subs: Arc<MapSubagents>,
    /// What `StructuredPermissions` emitted.
    pub(super) events: Arc<RecordingSink>,
    /// What the phase service emitted.
    pub(super) phase_sink: Arc<RecordingSink>,
    pub(super) now: Arc<AtomicI64>,
    /// What the dialogs published to the update stream.
    pub(super) stream: Arc<super::super::stream::StructuredStream>,
}

impl Fx {
    /// `h1` running, with a live session and a table-driven subagent lookup.
    pub(super) fn new() -> Self {
        let subs = Arc::new(MapSubagents::default());
        Self::with_subagents(subs.clone(), subs)
    }

    pub(super) fn with_subagents(lookup: Arc<dyn SubagentLookup>, subs: Arc<MapSubagents>) -> Self {
        let now = Arc::new(AtomicI64::new(T0));
        let c = Arc::clone(&now);
        let clock: crate::harness_phase::service::Clock =
            Arc::new(move || c.load(Ordering::SeqCst));
        let (phase, phase_sink) = PhaseService::test_with_clock_and_sink(Arc::clone(&clock));
        phase.spawned(H, ROOM, false);
        phase.claude_attached(H);
        phase.claude_event(H, &ClaudeEvent::AssistantTurn);
        let backend = Arc::new(FakeBackend {
            session: Mutex::new(Some(SessionRef {
                room_id: ROOM.to_owned(),
                session_id: "sess".to_owned(),
                cwd: "/work".to_owned(),
            })),
            live: AtomicBool::new(true),
            fail: Mutex::new(None),
            not_pending: AtomicBool::new(false),
            answers: Mutex::new(Vec::new()),
        });
        let events = Arc::new(RecordingSink::default());
        let stream = Arc::new(super::super::stream::StructuredStream::new());
        let perms = Arc::new(StructuredPermissions::new(PermissionsDeps {
            phase: DialogPhase::new(Arc::clone(&phase)),
            backend: backend.clone(),
            subagents: lookup,
            events: events.clone(),
            clock,
            stream: Arc::clone(&stream),
        }));
        Self {
            perms,
            phase,
            backend,
            subs,
            events,
            phase_sink,
            now,
            stream,
        }
    }

    pub(super) fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }

    pub(super) fn request(&self, id: Value, tool: &str, parent: Option<&str>) {
        self.perms.requested(H, permission(id, tool, parent));
    }

    pub(super) fn activity(&self) -> crate::harness_phase::HarnessActivity {
        self.phase.get(H).unwrap()
    }

    pub(super) fn phase(&self) -> ActivityPhase {
        self.activity().phase
    }

    pub(super) fn pending_ids(&self) -> Vec<Value> {
        self.perms
            .pending(H)
            .into_iter()
            .map(|d| d.request_id)
            .collect()
    }

    pub(super) fn allow(&self, id: &Value) -> Result<(), PermissionError> {
        self.perms
            .answer(H, id, &PermissionOutcome::Selected("allow".to_owned()))
    }

    /// Every `(from, to, source)` the phase stream reported, oldest first.
    pub(super) fn transitions(&self) -> Vec<(String, String, String)> {
        self.phase.flush_outputs();
        self.phase_sink
            .events()
            .into_iter()
            .inspect(|(e, _)| assert_eq!(e, HARNESS_PHASE_EVENT))
            .map(|(_, p)| serde_json::from_str::<Value>(&p).unwrap())
            .filter(|v| v["harnessId"] == H)
            .flat_map(|v| v["transitions"].as_array().cloned().unwrap_or_default())
            .map(|t| {
                let s = |k: &str| t[k].as_str().unwrap().to_owned();
                (s("from"), s("to"), s("source"))
            })
            .collect()
    }

    pub(super) fn transitions_from(&self, source: &str) -> usize {
        self.transitions().iter().filter(|t| t.2 == source).count()
    }

    /// The payloads of the client event, oldest first.
    pub(super) fn client_events(&self) -> Vec<Value> {
        self.events
            .events()
            .into_iter()
            .inspect(|(e, _)| assert_eq!(e, STRUCTURED_PERMISSIONS_EVENT))
            .map(|(_, p)| serde_json::from_str(&p).unwrap())
            .collect()
    }

    pub(super) fn pending_counts(&self) -> Vec<u64> {
        self.client_events()
            .iter()
            .map(|v| v["pending"].as_u64().unwrap())
            .collect()
    }
}

pub(super) fn permission(id: Value, tool: &str, parent: Option<&str>) -> PendingPermission {
    PendingPermission {
        request_id: id,
        tool_call_id: format!("tc-{tool}"),
        title: Some(format!("Run {tool}")),
        tool_name: Some(tool.to_owned()),
        parent_tool_use_id: parent.map(str::to_owned),
        options: vec![
            (
                "allow".to_owned(),
                "Allow".to_owned(),
                "allow_once".to_owned(),
            ),
            (
                "reject".to_owned(),
                "Reject".to_owned(),
                "reject_once".to_owned(),
            ),
        ],
    }
}

pub(super) fn dialog_ids(d: &[PendingDialog]) -> Vec<Value> {
    d.iter().map(|d| d.request_id.clone()).collect()
}
