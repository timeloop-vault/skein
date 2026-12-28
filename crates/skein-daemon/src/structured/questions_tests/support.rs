//! Shared fakes and builders for the `StructuredQuestions` tests (#1169).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::harness_update::HarnessUpdate;
use skein_proto::structured::{
    QuestionAnswer, QuestionOutcome, QuestionReply, StructuredStreamItem,
};

use super::super::dialog_phase::DialogPhase;
use super::super::events::PendingPermission;
use super::super::permission_seams::{
    AnswerError, QuestionBackend, ResolvedSubagent, STRUCTURED_QUESTIONS_EVENT, SessionRef,
    StructuredBackend, SubagentLookup,
};
use super::super::permissions::{PermissionsDeps, StructuredPermissions};
use super::super::questions::{QuestionError, QuestionsDeps, StructuredQuestions};
use super::super::stream::StructuredStream;
use crate::acp::{ElicitationOutcome, ElicitationRequest, PermissionOutcome};
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_phase::test_support::RecordingSink;
use crate::harness_phase::{ActivityPhase, PhaseService};
use crate::harness_runner::{StructuredPermissionSink, StructuredQuestionSink};
use crate::stream_sink::StreamSink;

pub(super) const H: &str = "h1";
pub(super) const ROOM: &str = "room-1";

pub(super) struct Backend {
    pub(super) live: AtomicBool,
    pub(super) fail: Mutex<Option<String>>,
    pub(super) not_pending: AtomicBool,
    pub(super) sent: Mutex<Vec<(Value, ElicitationOutcome)>>,
    /// When set, `answer` signals on the sender, then waits for the receiver.
    pub(super) gate: Mutex<Option<(Sender<()>, Receiver<()>)>>,
}

impl QuestionBackend for Backend {
    fn is_live(&self, _: &str) -> bool {
        self.live.load(Ordering::SeqCst)
    }

    fn answer(&self, _: &str, id: &Value, outcome: &ElicitationOutcome) -> Result<(), AnswerError> {
        let gate = self.gate.lock().take();
        if let Some((started, release)) = gate {
            started.send(()).unwrap();
            release.recv().unwrap();
        }
        if let Some(why) = self.fail.lock().clone() {
            return Err(why.into());
        }
        if self.not_pending.load(Ordering::SeqCst) {
            return Err(AnswerError::NotPending);
        }
        self.sent.lock().push((id.clone(), outcome.clone()));
        Ok(())
    }
}

/// The permission store's side of the shared phase.
pub(super) struct Permissions;

impl StructuredBackend for Permissions {
    fn session(&self, _: &str) -> Option<SessionRef> {
        Some(SessionRef {
            room_id: ROOM.to_owned(),
            session_id: "s".to_owned(),
            cwd: "/work".to_owned(),
        })
    }
    fn is_live(&self, _: &str) -> bool {
        true
    }
    fn answer(&self, _: &str, _: &Value, _: &PermissionOutcome) -> Result<(), AnswerError> {
        Ok(())
    }
}

impl SubagentLookup for Permissions {
    fn find(&self, _: &SessionRef, _: &str) -> Option<ResolvedSubagent> {
        None
    }
}

#[derive(Default)]
pub(super) struct Items(pub(super) Mutex<Vec<StructuredStreamItem>>);

pub(super) struct ItemSink(Arc<Items>);

impl StreamSink<StructuredStreamItem> for ItemSink {
    fn send(&self, item: StructuredStreamItem) -> Result<(), String> {
        self.0.0.lock().push(item);
        Ok(())
    }
    fn on_close(&self, _: Box<dyn FnOnce() + Send>) {}
}

pub(super) struct Fx {
    pub(super) questions: Arc<StructuredQuestions>,
    pub(super) permissions: StructuredPermissions,
    pub(super) phase: Arc<PhaseService>,
    pub(super) backend: Arc<Backend>,
    pub(super) events: Arc<RecordingSink>,
    pub(super) items: Arc<Items>,
    /// `(request id, question id)` of every question seen open.
    pub(super) ids: Mutex<Vec<(Value, String)>>,
}

impl Fx {
    pub(super) fn new() -> Self {
        let (phase, _) = PhaseService::test_with_clock_and_sink(Arc::new(|| 1_000));
        Self::over(phase)
    }

    pub(super) fn over(phase: Arc<PhaseService>) -> Self {
        phase.spawned(H, ROOM, false);
        phase.claude_attached(H);
        phase.claude_event(H, &ClaudeEvent::AssistantTurn);
        let dialog_phase = DialogPhase::new(Arc::clone(&phase));
        let backend = Arc::new(Backend {
            live: AtomicBool::new(true),
            fail: Mutex::new(None),
            not_pending: AtomicBool::new(false),
            sent: Mutex::new(Vec::new()),
            gate: Mutex::new(None),
        });
        let events = Arc::new(RecordingSink::default());
        let stream = Arc::new(StructuredStream::new());
        stream.session_started(H, "s");
        let items = Arc::new(Items::default());
        let _ = stream.attach(H, Box::new(ItemSink(Arc::clone(&items))));
        let questions = Arc::new(StructuredQuestions::new(QuestionsDeps {
            phase: Arc::clone(&dialog_phase),
            backend: backend.clone(),
            events: events.clone(),
            clock: phase.clock(),
            stream: Arc::clone(&stream),
        }));
        let permissions = StructuredPermissions::new(PermissionsDeps {
            phase: dialog_phase,
            backend: Arc::new(Permissions),
            subagents: Arc::new(Permissions),
            events: Arc::new(RecordingSink::default()),
            clock: phase.clock(),
            stream,
        });
        Self {
            questions,
            permissions,
            phase,
            backend,
            events,
            items,
            ids: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn ask(&self, id: u64) -> bool {
        self.ask_form(&form(id, 1))
    }

    pub(super) fn ask_form(&self, request: &ElicitationRequest) -> bool {
        let taken = self.questions.requested(H, ROOM, request);
        self.note_ids();
        taken
    }

    pub(super) fn note_ids(&self) {
        let updates = self.updates();
        let mut ids = self.ids.lock();
        for update in updates {
            if let HarnessUpdate::QuestionRequest { question } = update
                && !ids.iter().any(|(_, id)| *id == question.id)
            {
                let call = question.tool_call_id.trim_start_matches("toolu_");
                ids.push((json!(call.parse::<u64>().unwrap()), question.id));
            }
        }
    }

    /// The question id of the latest question with the request id `id`, or
    /// an id never minted.
    pub(super) fn qid(&self, id: u64) -> String {
        self.ids
            .lock()
            .iter()
            .rev()
            .find(|(request, _)| *request == json!(id))
            .map_or_else(|| format!("q_never_{id}"), |(_, q)| q.clone())
    }

    /// The request id behind a question id.
    pub(super) fn request_of(&self, question_id: &str) -> Value {
        let ids = self.ids.lock();
        ids.iter()
            .find(|(_, q)| q == question_id)
            .map(|(request, _)| request.clone())
            .unwrap()
    }

    pub(super) fn permit(&self, id: u64) {
        let permission = PendingPermission {
            request_id: json!(id),
            tool_call_id: "tc".to_owned(),
            title: None,
            tool_name: Some("Bash".to_owned()),
            parent_tool_use_id: None,
            options: vec![("ok".to_owned(), "Ok".to_owned(), "allow_once".to_owned())],
        };
        assert!(self.permissions.requested(H, permission));
    }

    pub(super) fn allow(&self, id: u64) {
        self.permissions
            .answer(H, &json!(id), &PermissionOutcome::Selected("ok".to_owned()))
            .unwrap();
    }

    pub(super) fn answer(&self, id: u64, answer: QuestionAnswer) -> Result<(), QuestionError> {
        self.questions.answer(H, &self.qid(id), answer)
    }

    pub(super) fn open(&self) -> Vec<Value> {
        self.questions
            .pending(H)
            .into_iter()
            .map(|q| self.request_of(&q.id))
            .collect()
    }

    pub(super) fn phase(&self) -> ActivityPhase {
        self.phase.get(H).unwrap().phase
    }

    pub(super) fn tool(&self) -> Option<String> {
        self.phase.get(H).unwrap().permission_tool
    }

    pub(super) fn counts(&self) -> Vec<u64> {
        self.events
            .events()
            .into_iter()
            .map(|(name, payload)| {
                assert_eq!(name, STRUCTURED_QUESTIONS_EVENT);
                let payload: Value = serde_json::from_str(&payload).unwrap();
                assert_eq!(payload["harnessId"], H);
                assert_eq!(payload["roomId"], ROOM);
                assert_eq!(payload.as_object().unwrap().len(), 3);
                payload["pending"].as_u64().unwrap()
            })
            .collect()
    }

    /// The updates published since the stream started.
    pub(super) fn updates(&self) -> Vec<HarnessUpdate> {
        self.items
            .0
            .lock()
            .iter()
            .filter_map(|item| match item {
                StructuredStreamItem::Update { update, .. } => Some(update.clone()),
                _ => None,
            })
            .collect()
    }

    /// The request ids of the resolved questions, in order.
    pub(super) fn resolved(&self) -> Vec<Value> {
        self.outcomes().into_iter().map(|(id, _)| id).collect()
    }

    pub(super) fn outcomes(&self) -> Vec<(Value, QuestionOutcome)> {
        self.updates()
            .into_iter()
            .filter_map(|update| match update {
                HarnessUpdate::QuestionResolved { id, outcome } => {
                    Some((self.request_of(&id), outcome))
                }
                _ => None,
            })
            .collect()
    }

    pub(super) fn sent(&self) -> Vec<(Value, ElicitationOutcome)> {
        self.backend.sent.lock().clone()
    }
}

/// An `AskUserQuestion` form of `questions` single choices between A and B.
pub(super) fn form(id: u64, questions: usize) -> ElicitationRequest {
    let properties: serde_json::Map<_, _> = (0..questions)
        .map(|i| {
            let property = json!({"type": "string", "oneOf": [{"const": "A"}, {"const": "B"}]});
            (format!("question_{i}"), property)
        })
        .collect();
    let mut request: ElicitationRequest = serde_json::from_value(json!({
        "toolCallId": format!("toolu_{id}"),
        "message": "Which?",
        "requestedSchema": {"properties": properties},
    }))
    .unwrap();
    request.id = json!(id);
    request
}

pub(super) fn chosen(labels: &[&str]) -> QuestionAnswer {
    QuestionAnswer::Answered {
        answers: labels
            .iter()
            .map(|&label| QuestionReply {
                selected: vec![label.to_owned()],
                text: None,
            })
            .collect(),
    }
}

pub(super) fn accept(content: Value) -> ElicitationOutcome {
    ElicitationOutcome::Accept { content }
}
