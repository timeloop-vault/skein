//! The harness record's agent reaching the structured session's spec (#937).

use super::*;

fn set_agent(fx: &Fx, agent: Option<&str>) {
    fx.daemon
        .rooms
        .edit_harness("test", "r1", "h1", |h| {
            h.agent = agent.map(str::to_owned);
        })
        .unwrap();
}

#[test]
fn a_stored_agent_reaches_the_session_spec() {
    let (fx, state) = structured_fixture();
    set_agent(&fx, Some("x"));
    fx.runner().reconcile_now();
    assert_eq!(state.attempts.lock()[0].agent.as_deref(), Some("x"));
}

#[test]
fn no_agent_and_a_blank_agent_are_none() {
    for agent in [None, Some(""), Some("  \t")] {
        let (fx, state) = structured_fixture();
        set_agent(&fx, agent);
        fx.runner().reconcile_now();
        assert_eq!(state.starts(), 1);
        assert_eq!(state.attempts.lock()[0].agent, None, "{agent:?}");
    }
}

#[test]
fn an_agent_not_accepted_is_a_failed_start_named_once_and_not_retried() {
    let (fx, state) = structured_fixture();
    set_agent(&fx, Some("ghost"));
    *state.fail.lock() = Some(SessionError::AgentNotAccepted {
        requested: "ghost".to_owned(),
    });
    fx.runner().reconcile_now();

    let why = fx.runner().structured_start_error("h1").unwrap();
    assert!(why.contains("ghost"), "{why}");
    assert!(fx.runner().structured_info("h1").is_none(), "no entry");
    assert_eq!(phase(&fx), Some(ActivityPhase::Exited));
    fx.runner().reconcile_now();
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 1, "not retried until the spec changes");

    // A changed spec (restart) tries again.
    restart(&fx);
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
}
