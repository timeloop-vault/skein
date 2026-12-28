//! Closing without an answer, and what the phase does.

use std::sync::Arc;

use serde_json::json;
use skein_proto::structured::{QuestionAnswer, QuestionOutcome};

use super::super::questions::QuestionError;
use super::support::{Fx, H, chosen};
use crate::acp::ElicitationOutcome;
use crate::harness_events_claude::ClaudeEvent;
use crate::harness_phase::stream::PhaseView;
use crate::harness_phase::{ActivityPhase, PhaseService};
use crate::harness_runner::StructuredQuestionSink;

#[test]
fn the_agents_cancel_closes_the_question() {
    let fx = Fx::new();
    fx.ask(1);
    fx.questions.cancelled(H, &json!(1));
    fx.questions.cancelled(H, &json!(1));
    assert_eq!(fx.open().len(), 0);
    assert_eq!(fx.outcomes(), [(json!(1), QuestionOutcome::Withdrawn)]);
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.counts(), [1, 0]);
    assert_eq!(fx.sent().len(), 0);
}

#[test]
fn a_turn_cancel_replies_cancel_to_every_question_and_closes_them() {
    let fx = Fx::new();
    fx.ask(1);
    fx.ask(2);
    fx.questions.turn_cancelled(H);
    assert_eq!(
        fx.sent(),
        [
            (json!(1), ElicitationOutcome::Cancel),
            (json!(2), ElicitationOutcome::Cancel),
        ]
    );
    assert_eq!(fx.open().len(), 0);
    let withdrawn = QuestionOutcome::Withdrawn;
    assert_eq!(
        fx.outcomes(),
        [(json!(1), withdrawn), (json!(2), withdrawn)]
    );
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.counts(), [1, 2, 0]);
    assert_eq!(
        fx.answer(1, QuestionAnswer::Declined),
        Err(QuestionError::AlreadyAnswered)
    );
    // Nothing open: nothing said.
    fx.questions.turn_cancelled(H);
    assert_eq!(fx.counts(), [1, 2, 0]);
}

#[test]
fn the_session_end_closes_all_without_a_reply() {
    let fx = Fx::new();
    fx.ask(1);
    fx.ask(2);
    fx.questions.session_ended(H);
    assert_eq!(fx.open().len(), 0);
    let withdrawn = QuestionOutcome::Withdrawn;
    assert_eq!(
        fx.outcomes(),
        [(json!(1), withdrawn), (json!(2), withdrawn)]
    );
    assert_eq!(fx.phase(), ActivityPhase::Running);
    assert_eq!(fx.counts(), [1, 2, 0]);
    assert_eq!(fx.sent().len(), 0);
    assert_eq!(
        fx.answer(2, QuestionAnswer::Declined),
        Err(QuestionError::AlreadyAnswered)
    );
}

#[test]
fn the_phase_is_released_only_when_dialogs_and_questions_are_both_gone() {
    for question_first in [false, true] {
        for close_question_first in [false, true] {
            let fx = Fx::new();
            if question_first {
                fx.ask(1);
                fx.permit(2);
            } else {
                fx.permit(2);
                fx.ask(1);
            }
            // The permission's marking shows while both are open.
            assert_eq!(fx.tool().as_deref(), Some("Bash"));

            if close_question_first {
                fx.answer(1, chosen(&["A"])).unwrap();
                assert_eq!(fx.tool().as_deref(), Some("Bash"));
            } else {
                fx.allow(2);
                assert_eq!(fx.tool().as_deref(), Some("AskUserQuestion"));
            }
            assert_eq!(fx.phase(), ActivityPhase::Permission);

            if close_question_first {
                fx.allow(2);
            } else {
                fx.answer(1, chosen(&["A"])).unwrap();
            }
            assert_eq!(fx.phase(), ActivityPhase::Running);
        }
    }
}

#[test]
fn an_unrelated_subagents_tool_result_does_not_release_an_open_question() {
    let fx = Fx::new();
    fx.ask(1);
    fx.phase.claude_event(
        H,
        &ClaudeEvent::SubagentToolResult {
            agent_id: "A".to_owned(),
        },
    );
    assert_eq!(fx.phase(), ActivityPhase::Permission);
    let view = PhaseView::from(&fx.phase.get(H).unwrap());
    assert!(view.question);

    fx.answer(1, chosen(&["A"])).unwrap();
    assert_eq!(fx.phase(), ActivityPhase::Running);
}

/// On a turn cancel the adapter's `$/cancel_request` and Skein's own close
/// meet on one question, in either order.
#[test]
fn the_agents_cancel_and_a_turn_cancel_close_a_question_once() {
    for agent_first in [true, false] {
        let (phase, phase_events) = PhaseService::test_with_clock_and_sink(Arc::new(|| 1_000));
        let fx = Fx::over(phase);
        fx.ask(1);
        if agent_first {
            fx.questions.cancelled(H, &json!(1));
            fx.questions.turn_cancelled(H);
        } else {
            fx.questions.turn_cancelled(H);
            fx.questions.cancelled(H, &json!(1));
        }
        assert_eq!(fx.resolved(), [json!(1)], "{agent_first}");
        assert_eq!(fx.counts(), [1, 0]);
        assert_eq!(fx.phase(), ActivityPhase::Running);
        fx.phase.flush_outputs();
        let releases = phase_events
            .events()
            .iter()
            .filter(|(_, p)| p.contains("acp-permission-resolved"))
            .count();
        assert_eq!(releases, 1);
        assert_eq!(
            fx.answer(1, chosen(&["A"])),
            Err(QuestionError::AlreadyAnswered)
        );
    }
}
