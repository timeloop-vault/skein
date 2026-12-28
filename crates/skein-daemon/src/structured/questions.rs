//! The open `AskUserQuestion` questions of structured Claude harnesses
//! (#1169), the sibling of [`super::permissions`]: in memory only, per harness,
//! oldest first. The phase is moved through [`DialogPhase`], shared with the
//! permission store.
//!
//! A client knows a question by the id minted here. The adapter's request id
//! restarts at 0 in every adapter session, so it stays inside the store: it
//! addresses the reply and matches `$/cancel_request`.
//!
//! The ids of closed questions outlive the session, so a late answer reads
//! `already_answered`. Nothing drops them: at most [`CLOSED_KEPT`] per harness.
//!
//! Exactly one reply reaches the adapter per question: an answer claims the
//! question under the lock before it is sent, and a turn cancel removes the
//! questions before it sends its `cancel`.
//!
//! The elicitation request names no parent tool use, so `agent_id` and
//! `agent_type` are always `None`: a subagent's question is not attributed.
//!
//! Locks: as in the permission store, `state` is held across the phase, stream
//! and event calls, never across the backend's answer.
//!
//! Logs: harness ids and counts only; never question text, options, answers or
//! a form's message.

use std::collections::{HashMap, VecDeque};
use std::fmt::{self, Write as _};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::Serialize;
use serde_json::Value;
use skein_proto::harness_update::HarnessUpdate;
use skein_proto::structured::{PendingQuestion, QuestionAnswer, QuestionOutcome};

use super::dialog_phase::DialogPhase;
use super::permission_seams::{AnswerError, QuestionBackend, STRUCTURED_QUESTIONS_EVENT};
use super::permissions::Clock;
use super::question_form::{InvalidAnswer, capped, form_content, questions_from_form};
use super::stream::StructuredStream;
use crate::acp::{ElicitationOutcome, ElicitationRequest};
use crate::devices::random_bytes;
use crate::event_sink::{self, SharedEventSink};
use crate::harness_phase::PermissionOpen;
use crate::harness_runner::StructuredQuestionSink;

/// Closed question ids remembered per harness, to tell a late answer from an
/// unknown one.
const CLOSED_KEPT: usize = 64;
/// Bytes kept of the message of a form Skein declines.
const MAX_DECLINED_MESSAGE_BYTES: usize = 512;

/// What a user's "decline" sends: `decline` makes Claude continue with "the
/// user did not answer"; `cancel` reads to Claude as a failed tool call.
fn declined_outcome() -> ElicitationOutcome {
    ElicitationOutcome::Decline
}

/// A new question id: `q_` and 128 bits from the OS CSPRNG in hex.
fn mint_id() -> Result<String, String> {
    let mut id = String::from("q_");
    for byte in random_bytes::<16>()? {
        let _ = write!(id, "{byte:02x}");
    }
    Ok(id)
}

/// Why a question could not be answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuestionError {
    /// No such pending question (never opened, or withdrawn by the agent).
    UnknownRequest,
    /// Already answered, being answered, or closed.
    AlreadyAnswered,
    /// The answers do not fit the questions.
    InvalidAnswer(String),
    /// The session is gone.
    NotRunning,
    /// The session is up but the answer could not be sent.
    SendFailed(String),
}

impl QuestionError {
    /// The stable code a client branches on.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownRequest => "unknown_request",
            Self::AlreadyAnswered => "already_answered",
            Self::InvalidAnswer(_) => "invalid_answer",
            Self::NotRunning => "not_running",
            Self::SendFailed(_) => "send_failed",
        }
    }
}

impl fmt::Display for QuestionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sentence = match self {
            Self::UnknownRequest => "no such pending question",
            Self::AlreadyAnswered => "that question was already answered or closed",
            Self::InvalidAnswer(why) | Self::SendFailed(why) => why,
            Self::NotRunning => "the structured session is not running",
        };
        write!(f, "{}: {sentence}", self.code())
    }
}

impl From<InvalidAnswer> for QuestionError {
    fn from(why: InvalidAnswer) -> Self {
        Self::InvalidAnswer(why.to_string())
    }
}

/// What a client is told when a harness's questions change.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QuestionsChanged<'a> {
    harness_id: &'a str,
    room_id: &'a str,
    pending: usize,
}

/// What it is built from.
pub struct QuestionsDeps {
    /// Shared with the permission store.
    pub phase: Arc<DialogPhase>,
    pub backend: Arc<dyn QuestionBackend>,
    pub events: SharedEventSink,
    pub clock: Clock,
    pub stream: Arc<StructuredStream>,
}

struct Open {
    /// The adapter's request id, in this session only.
    request_id: Value,
    question: PendingQuestion,
    /// An answer is being sent.
    answering: bool,
}

#[derive(Default)]
struct Harness {
    room_id: String,
    /// Oldest first.
    open: Vec<Open>,
    /// Ids of closed questions, oldest first, at most [`CLOSED_KEPT`].
    closed: VecDeque<String>,
}

impl Harness {
    fn remember(&mut self, id: String) {
        if self.closed.len() == CLOSED_KEPT {
            self.closed.pop_front();
        }
        self.closed.push_back(id);
    }
}

pub struct StructuredQuestions {
    phase: Arc<DialogPhase>,
    backend: Arc<dyn QuestionBackend>,
    events: SharedEventSink,
    clock: Clock,
    stream: Arc<StructuredStream>,
    state: Mutex<HashMap<String, Harness>>,
}

impl StructuredQuestions {
    #[must_use]
    pub fn new(deps: QuestionsDeps) -> Self {
        Self {
            phase: deps.phase,
            backend: deps.backend,
            events: deps.events,
            clock: deps.clock,
            stream: deps.stream,
            state: Mutex::new(HashMap::new()),
        }
    }

    /// The harness's open questions, oldest first.
    #[must_use]
    pub fn pending(&self, harness_id: &str) -> Vec<PendingQuestion> {
        self.state
            .lock()
            .get(harness_id)
            .map(|h| h.open.iter().map(|o| o.question.clone()).collect())
            .unwrap_or_default()
    }

    /// Every harness's open questions, ordered by when they opened, then id.
    #[must_use]
    pub fn pending_all(&self) -> Vec<PendingQuestion> {
        let mut all: Vec<PendingQuestion> = self
            .state
            .lock()
            .values()
            .flat_map(|h| h.open.iter().map(|o| o.question.clone()))
            .collect();
        all.sort_by(|a, b| (a.opened_at_ms, &a.id).cmp(&(b.opened_at_ms, &b.id)));
        all
    }

    /// Answer one open question. The first answer wins; the question stays
    /// open when the answer does not fit or cannot be sent.
    ///
    /// # Errors
    /// [`QuestionError`].
    pub fn answer(
        &self,
        harness_id: &str,
        question_id: &str,
        answer: QuestionAnswer,
    ) -> Result<(), QuestionError> {
        let declined = matches!(answer, QuestionAnswer::Declined);
        let (request_id, outcome) = self.claim(harness_id, question_id, answer)?;
        let this = |o: &Open| o.question.id == question_id;
        if let Err(e) = self.backend.answer(harness_id, &request_id, &outcome) {
            if !self.backend.is_live(harness_id) {
                self.unclaim(harness_id, question_id);
                return Err(QuestionError::NotRunning);
            }
            return Err(match e {
                // Withdrawn by the agent, or closed by a turn cancel that ran
                // meanwhile.
                AnswerError::NotPending => {
                    if self.remove(harness_id, this, QuestionOutcome::Withdrawn) {
                        QuestionError::UnknownRequest
                    } else {
                        QuestionError::AlreadyAnswered
                    }
                }
                AnswerError::Failed(why) => {
                    self.unclaim(harness_id, question_id);
                    QuestionError::SendFailed(why)
                }
            });
        }
        tracing::info!(
            harness = %harness_id,
            question = %question_id,
            declined,
            "structured: question answered"
        );
        let closed_as = if declined {
            QuestionOutcome::Declined
        } else {
            QuestionOutcome::Answered
        };
        self.remove(harness_id, this, closed_as);
        Ok(())
    }

    /// Check the answer and mark the question as being answered. Returns the
    /// adapter's request id and what to send it.
    fn claim(
        &self,
        harness_id: &str,
        question_id: &str,
        answer: QuestionAnswer,
    ) -> Result<(Value, ElicitationOutcome), QuestionError> {
        let mut state = self.state.lock();
        let harness = state
            .get_mut(harness_id)
            .ok_or(QuestionError::UnknownRequest)?;
        let Some(open) = harness
            .open
            .iter_mut()
            .find(|o| o.question.id == question_id)
        else {
            return Err(if harness.closed.iter().any(|id| id == question_id) {
                QuestionError::AlreadyAnswered
            } else {
                QuestionError::UnknownRequest
            });
        };
        if open.answering {
            return Err(QuestionError::AlreadyAnswered);
        }
        let outcome = match answer {
            QuestionAnswer::Answered { answers } => ElicitationOutcome::Accept {
                content: form_content(&open.question.questions, &answers)?,
            },
            QuestionAnswer::Declined => declined_outcome(),
        };
        open.answering = true;
        Ok((open.request_id.clone(), outcome))
    }

    fn unclaim(&self, harness_id: &str, question_id: &str) {
        let mut state = self.state.lock();
        if let Some(open) = state
            .get_mut(harness_id)
            .and_then(|h| h.open.iter_mut().find(|o| o.question.id == question_id))
        {
            open.answering = false;
        }
    }

    /// Remove one question and settle the phase. Returns whether it was open.
    fn remove(
        &self,
        harness_id: &str,
        is_it: impl Fn(&Open) -> bool,
        outcome: QuestionOutcome,
    ) -> bool {
        let mut state = self.state.lock();
        let Some(harness) = state.get_mut(harness_id) else {
            return false;
        };
        let Some(at) = harness.open.iter().position(is_it) else {
            return false;
        };
        let gone = harness.open.remove(at);
        self.resolved(harness_id, gone.question.id.clone(), outcome);
        harness.remember(gone.question.id);
        if harness.open.is_empty() {
            self.phase.questions_closed(harness_id);
        } else {
            self.phase
                .question_opened(harness_id, PermissionOpen::Always);
        }
        self.emit(harness_id, &harness.room_id, harness.open.len());
        true
    }

    /// Close every open question of a harness as withdrawn. Returns their
    /// request ids, empty when none was open (then nothing is said).
    fn withdraw_all(&self, harness_id: &str) -> Vec<Value> {
        let mut state = self.state.lock();
        let Some(harness) = state.get_mut(harness_id) else {
            return Vec::new();
        };
        if harness.open.is_empty() {
            return Vec::new();
        }
        let ids = std::mem::take(&mut harness.open)
            .into_iter()
            .map(|open| {
                self.resolved(
                    harness_id,
                    open.question.id.clone(),
                    QuestionOutcome::Withdrawn,
                );
                harness.remember(open.question.id);
                open.request_id
            })
            .collect();
        self.phase.questions_closed(harness_id);
        self.emit(harness_id, &harness.room_id, 0);
        ids
    }

    fn resolved(&self, harness_id: &str, id: String, outcome: QuestionOutcome) {
        self.stream
            .publish(harness_id, HarnessUpdate::QuestionResolved { id, outcome });
    }

    fn emit(&self, harness_id: &str, room_id: &str, pending: usize) {
        let payload = QuestionsChanged {
            harness_id,
            room_id,
            pending,
        };
        if let Err(e) = event_sink::emit(self.events.as_ref(), STRUCTURED_QUESTIONS_EVENT, &payload)
        {
            tracing::warn!(harness = %harness_id, error = %e, "structured: questions event failed");
        }
    }
}

impl StructuredQuestionSink for StructuredQuestions {
    fn requested(&self, harness_id: &str, room_id: &str, request: &ElicitationRequest) -> bool {
        if !self.backend.is_live(harness_id) {
            tracing::debug!(harness = %harness_id, "structured: form request for a session that is not live; dropped");
            return false;
        }
        let Some(questions) = questions_from_form(request) else {
            tracing::info!(harness = %harness_id, "structured: form declined");
            self.stream.publish(
                harness_id,
                HarnessUpdate::FormDeclined {
                    message: capped(&request.message, MAX_DECLINED_MESSAGE_BYTES),
                },
            );
            return false;
        };
        let id = match mint_id() {
            Ok(id) => id,
            Err(error) => {
                tracing::warn!(harness = %harness_id, error, "structured: no id for a question");
                return false;
            }
        };
        let question = PendingQuestion {
            id,
            harness_id: harness_id.to_owned(),
            room_id: room_id.to_owned(),
            // A question form always has one (`questions_from_form`).
            tool_call_id: request.tool_call_id.clone().unwrap_or_default(),
            agent_id: None,
            agent_type: None,
            opened_at_ms: (self.clock)(),
            questions,
        };

        let mut state = self.state.lock();
        let harness = state.entry(harness_id.to_owned()).or_default();
        room_id.clone_into(&mut harness.room_id);
        if harness.open.iter().any(|o| o.request_id == request.id) {
            // Still open from the first time: it must not be cancelled.
            return true;
        }
        let when = if harness.open.is_empty() {
            PermissionOpen::Always
        } else {
            PermissionOpen::IfNotOpen
        };
        self.stream.publish(
            harness_id,
            HarnessUpdate::QuestionRequest {
                question: question.clone(),
            },
        );
        tracing::info!(
            harness = %harness_id,
            question = %question.id,
            pending = harness.open.len() + 1,
            "structured: question asked"
        );
        harness.open.push(Open {
            request_id: request.id.clone(),
            question,
            answering: false,
        });
        self.phase.question_opened(harness_id, when);
        self.emit(harness_id, &harness.room_id, harness.open.len());
        true
    }

    fn cancelled(&self, harness_id: &str, request_id: &Value) {
        let is_it = |o: &Open| o.request_id == *request_id;
        if self.remove(harness_id, is_it, QuestionOutcome::Withdrawn) {
            tracing::info!(harness = %harness_id, "structured: question withdrawn by the agent");
        }
    }

    fn turn_cancelled(&self, harness_id: &str) {
        let ids = self.withdraw_all(harness_id);
        if ids.is_empty() {
            return;
        }
        tracing::info!(
            harness = %harness_id,
            closed = ids.len(),
            "structured: turn cancelled with questions open"
        );
        for id in &ids {
            match self
                .backend
                .answer(harness_id, id, &ElicitationOutcome::Cancel)
            {
                Ok(()) | Err(AnswerError::NotPending) => {}
                Err(AnswerError::Failed(error)) => {
                    tracing::warn!(harness = %harness_id, error, "structured: a question was not cancelled");
                }
            }
        }
    }

    fn session_ended(&self, harness_id: &str) {
        let dropped = self.withdraw_all(harness_id).len();
        if dropped > 0 {
            tracing::info!(
                harness = %harness_id,
                dropped,
                "structured: session ended with questions open"
            );
        }
    }
}
