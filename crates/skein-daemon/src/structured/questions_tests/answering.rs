//! Answering, declining and the ways an answer is refused.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::channel;

use serde_json::json;
use skein_proto::structured::{QuestionAnswer, QuestionOutcome};

use super::super::questions::QuestionError;
use super::support::{Fx, H, accept, chosen, form};
use crate::acp::ElicitationOutcome;
use crate::harness_phase::ActivityPhase;

#[test]
fn answers_send_their_content_and_close() {
    let fx = Fx::new();
    fx.ask(1);
    assert!(fx.ask_form(&form(2, 2)));

    fx.answer(1, chosen(&["A"])).unwrap();
    assert_eq!(fx.open(), [json!(2)]);
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    fx.answer(2, chosen(&["B", "A"])).unwrap();

    assert_eq!(
        fx.sent(),
        [
            (json!(1), accept(json!({"question_0": "A"}))),
            (
                json!(2),
                accept(json!({"question_0": "B", "question_1": "A"}))
            ),
        ]
    );
    assert_eq!(fx.open().len(), 0);
    let answered = QuestionOutcome::Answered;
    assert_eq!(fx.outcomes(), [(json!(1), answered), (json!(2), answered)]);
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.counts(), [1, 2, 1, 0]);
}

#[test]
fn declining_sends_decline() {
    let fx = Fx::new();
    fx.ask(1);
    fx.answer(1, QuestionAnswer::Declined).unwrap();
    assert_eq!(fx.sent(), [(json!(1), ElicitationOutcome::Decline)]);
    assert_eq!(fx.outcomes(), [(json!(1), QuestionOutcome::Declined)]);
    assert_eq!(fx.phase(), ActivityPhase::Running);
}

#[test]
fn a_second_answer_and_an_unknown_id_are_told_apart() {
    let fx = Fx::new();
    let unknown = fx.answer(9, QuestionAnswer::Declined).unwrap_err();
    assert_eq!(
        unknown.to_string(),
        "unknown_request: no such pending question"
    );
    fx.ask(1);
    fx.answer(1, QuestionAnswer::Declined).unwrap();
    let late = fx.answer(1, chosen(&["A"])).unwrap_err();
    assert_eq!(
        late.to_string(),
        "already_answered: that question was already answered or closed"
    );
    assert_eq!(
        fx.answer(9, QuestionAnswer::Declined),
        Err(QuestionError::UnknownRequest)
    );
    assert_eq!(fx.sent().len(), 1);
}

#[test]
fn concurrent_answers_send_one_reply() {
    let fx = Fx::new();
    fx.ask(1);
    let (started_tx, started) = channel();
    let (release, release_rx) = channel();
    *fx.backend.gate.lock() = Some((started_tx, release_rx));
    let questions = Arc::clone(&fx.questions);
    let qid = fx.qid(1);
    let first = std::thread::spawn(move || questions.answer(H, &qid, QuestionAnswer::Declined));
    started.recv().unwrap();

    assert_eq!(
        fx.answer(1, chosen(&["A"])),
        Err(QuestionError::AlreadyAnswered)
    );
    release.send(()).unwrap();
    first.join().unwrap().unwrap();
    assert_eq!(fx.sent(), [(json!(1), ElicitationOutcome::Decline)]);
}

#[test]
fn an_invalid_answer_keeps_the_question_open() {
    let fx = Fx::new();
    fx.ask(1);
    let error = fx.answer(1, chosen(&["C"])).unwrap_err();
    assert_eq!(error.code(), "invalid_answer");
    assert_eq!(
        error.to_string(),
        "invalid_answer: Question 1 has a selection that is not one of its options."
    );
    assert_eq!(fx.open(), [json!(1)]);
    assert_eq!(fx.sent().len(), 0);
    fx.answer(1, chosen(&["A"])).unwrap();
}

#[test]
fn a_send_failure_keeps_the_question_open() {
    let fx = Fx::new();
    fx.ask(1);
    *fx.backend.fail.lock() = Some("pipe broke".to_owned());
    assert_eq!(
        fx.answer(1, chosen(&["A"])),
        Err(QuestionError::SendFailed("pipe broke".to_owned()))
    );
    fx.backend.live.store(false, Ordering::SeqCst);
    assert_eq!(fx.answer(1, chosen(&["A"])), Err(QuestionError::NotRunning));
    assert_eq!(fx.open(), [json!(1)]);
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    // Still answerable: the claim was given back.
    fx.backend.live.store(true, Ordering::SeqCst);
    *fx.backend.fail.lock() = None;
    fx.answer(1, chosen(&["A"])).unwrap();
}

#[test]
fn a_request_the_connection_dropped_is_removed() {
    let fx = Fx::new();
    fx.ask(1);
    fx.backend.not_pending.store(true, Ordering::SeqCst);
    assert_eq!(
        fx.answer(1, chosen(&["A"])),
        Err(QuestionError::UnknownRequest)
    );
    assert_eq!(fx.open().len(), 0);
    assert_eq!(fx.phase(), ActivityPhase::Running);
}
