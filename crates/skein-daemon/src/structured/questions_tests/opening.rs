//! Opening, listing, ids and forms Skein does not take.

use std::sync::atomic::Ordering;

use serde_json::json;
use skein_proto::harness_update::HarnessUpdate;
use skein_proto::structured::QuestionAnswer;

use super::super::questions::QuestionError;
use super::support::{Fx, H, ROOM, form};
use crate::harness_phase::ActivityPhase;
use crate::harness_runner::StructuredQuestionSink;

#[test]
fn a_question_opens_lists_publishes_and_marks_the_phase() {
    let fx = Fx::new();
    assert!(fx.ask(1));
    assert!(fx.ask(2));
    // The same request again is still the same question.
    assert!(fx.ask(1));

    assert_eq!(fx.open(), [json!(1), json!(2)]);
    let first = fx.questions.pending(H).remove(0);
    assert_eq!(first.tool_call_id, "toolu_1");
    assert_eq!(first.opened_at_ms, 1_000);
    assert_eq!((first.agent_id, first.agent_type), (None, None));
    assert_eq!(first.questions[0].question, "Which?");
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    assert_eq!(fx.tool().as_deref(), Some("AskUserQuestion"));
    assert_eq!(fx.counts(), [1, 2]);
    let asked = fx
        .updates()
        .into_iter()
        .filter(|u| matches!(u, HarnessUpdate::QuestionRequest { .. }))
        .count();
    assert_eq!(asked, 2);
}

#[test]
fn only_the_latest_closed_ids_are_remembered_past_the_session_end() {
    let fx = Fx::new();
    for id in 0..65 {
        fx.ask(id);
        fx.questions.cancelled(H, &json!(id));
    }
    let declined = || QuestionAnswer::Declined;
    assert_eq!(fx.answer(0, declined()), Err(QuestionError::UnknownRequest));
    assert_eq!(
        fx.answer(1, declined()),
        Err(QuestionError::AlreadyAnswered)
    );
    fx.questions.session_ended(H);
    assert_eq!(
        fx.answer(1, declined()),
        Err(QuestionError::AlreadyAnswered)
    );
}

#[test]
fn ids_are_well_formed_unique_and_bound_to_their_harness() {
    let fx = Fx::new();
    fx.ask(0);
    let first = fx.qid(0);
    fx.questions.session_ended(H);
    // The next adapter session counts from 0 again.
    fx.ask(0);
    let second = fx.qid(0);
    assert_ne!(first, second);
    for id in [&first, &second] {
        let hex = id.strip_prefix("q_").unwrap();
        assert_eq!(hex.len(), 32, "{id}");
        assert!(hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }
    let question = fx.questions.pending(H).remove(0);
    assert_eq!(
        (question.harness_id.as_str(), question.room_id.as_str()),
        (H, ROOM)
    );
    assert_eq!(
        fx.questions.answer(H, &first, QuestionAnswer::Declined),
        Err(QuestionError::AlreadyAnswered)
    );
    assert!(fx.questions.requested("h2", "room-2", &form(0, 1)));
    let other = fx.questions.pending("h2").remove(0).id;
    assert_eq!(
        fx.questions.answer(H, &other, QuestionAnswer::Declined),
        Err(QuestionError::UnknownRequest)
    );
    // `$/cancel_request` of request 0 closes this harness's question only.
    fx.questions.cancelled(H, &json!(0));
    assert_eq!(fx.questions.pending(H).len(), 0);
    assert_eq!(fx.questions.pending_all().len(), 1);
}

#[test]
fn another_form_is_declined_with_a_note() {
    let fx = Fx::new();
    let mut request = form(1, 1);
    request.tool_call_id = None;
    request.message = format!("a{}", "ö".repeat(512));
    assert!(!fx.questions.requested(H, ROOM, &request));
    let [HarnessUpdate::FormDeclined { message }] = &fx.updates()[..] else {
        panic!("one form_declined");
    };
    assert_eq!(message.len(), 511);
    assert_eq!(fx.open().len(), 0);
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.counts().len(), 0);
}

#[test]
fn a_session_that_is_not_live_takes_nothing() {
    let fx = Fx::new();
    fx.backend.live.store(false, Ordering::SeqCst);
    assert!(!fx.ask(1));
    assert_eq!(fx.open().len(), 0);
    assert_eq!(fx.updates().len(), 0);
    assert_eq!(fx.counts().len(), 0);
}
