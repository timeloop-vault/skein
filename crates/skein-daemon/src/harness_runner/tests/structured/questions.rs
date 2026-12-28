//! A structured session's `AskUserQuestion` over the daemon's own question
//! store (#1169): the wiring from the session's callbacks to the store and
//! back to the handle. The store itself is `structured::questions_tests`.

use serde_json::json;

use super::*;
use crate::acp::{ElicitationOutcome, ElicitationRequest};

fn form(id: u64) -> ElicitationRequest {
    let mut request: ElicitationRequest = serde_json::from_value(json!({
        "toolCallId": "toolu_1",
        "message": "Which?",
        "requestedSchema": {"properties": {"question_0": {"type": "string"}}},
    }))
    .unwrap();
    request.id = json!(id);
    request
}

#[test]
fn a_question_is_stored_withdrawn_cancelled_with_the_turn_and_ends_with_the_session() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    let events = state.events(0);
    let pending = || fx.daemon.questions.pending("h1").len();

    assert!(events.elicitation_requested(&form(1)));
    assert!(events.elicitation_requested(&form(2)));
    assert_eq!(pending(), 2);
    assert_eq!(phase(&fx), Some(ActivityPhase::Permission));

    events.elicitation_cancelled(&json!(1));
    assert_eq!(pending(), 1);

    fx.runner().structured_cancel_turn("h1").unwrap();
    assert_eq!(pending(), 0);
    assert_eq!(
        *state.handle(0).elicitations.lock(),
        [(json!(2), ElicitationOutcome::Cancel)]
    );
    assert_eq!(phase(&fx), Some(ActivityPhase::Running));

    assert!(events.elicitation_requested(&form(3)));
    fx.runner().stop_structured("h1", false);
    assert_eq!(pending(), 0);
    // Nothing of the stopped session reaches the store any more.
    assert!(!events.elicitation_requested(&form(4)));
}
