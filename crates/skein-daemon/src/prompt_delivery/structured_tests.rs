//! A structured harness (#937): the gate, the send and a mail nudge, against
//! the fake env. The PTY sequence (paste, gap, Enter) stays pinned by
//! `send::tests::pastes_immediately_then_submits_after_the_gap`.

#![allow(clippy::assert_is_empty)]

use skein_proto::harness_kind::HarnessKind;

use super::env::UnreadMail;
use super::facts::GateFacts;
use super::gate::{GateMode, RefusalCode, can_insert, can_send};
use super::mail::Mail;
use super::mail_settle::NUDGE_SETTLE_MS;
use super::send::{SendEvent, SendOpts, SendStart, Sender};
use super::test_support::{Fake, T0};
use crate::harness_phase::ActivityPhase;

const ID: &str = "h1";

fn facts(over: impl FnOnce(&mut GateFacts)) -> GateFacts {
    let mut f = Fake::structured_fake().facts;
    over(&mut f);
    f
}

fn refusal(f: &GateFacts, body: &str) -> RefusalCode {
    can_send(f, body).expect_err("should refuse").code
}

#[test]
fn a_live_waiting_structured_harness_takes_a_multi_line_prompt_with_no_terminal_facts() {
    let f = facts(|f| {
        f.bracketed_paste = false;
        f.last_output_at = None;
        f.phase.as_mut().unwrap().launch_signal_at = Some(f.now_ms);
        f.phase.as_mut().unwrap().adapter_heard = false;
    });
    // A launch signal with no adapter would hold a PTY harness; here it does not.
    assert_eq!(can_send(&f, "one\ntwo"), Ok(()));
    assert_eq!(can_send(&facts(|_| {}), "one\ntwo"), Ok(()));
}

#[test]
fn a_structured_harness_that_is_not_live_is_refused() {
    let f = facts(|f| f.structured_live = false);
    assert_eq!(refusal(&f, "x"), RefusalCode::NotReady);
    // A live PTY does not stand in for a session.
    let f = facts(|f| {
        f.structured_live = false;
        f.pty_live = true;
    });
    assert_eq!(refusal(&f, "x"), RefusalCode::NotReady);
}

#[test]
fn the_other_checks_apply_to_a_structured_harness_unchanged() {
    let f = facts(|f| f.phase.as_mut().unwrap().phase = ActivityPhase::Permission);
    assert_eq!(refusal(&f, "x"), RefusalCode::Permission);
    let f = facts(|f| f.phase.as_mut().unwrap().question_open = true);
    assert_eq!(refusal(&f, "x"), RefusalCode::QuestionOpen);
    let f = facts(|f| f.phase.as_mut().unwrap().phase = ActivityPhase::Running);
    assert_eq!(refusal(&f, "x"), RefusalCode::NotAtStoppingPoint);
    let f = facts(|f| f.runs_its_tool = false);
    assert_eq!(refusal(&f, "x"), RefusalCode::RunsShell);
    let f = facts(|f| f.phase.as_mut().unwrap().injected = false);
    assert_eq!(refusal(&f, "x"), RefusalCode::NotInjected);
    let f = facts(|f| f.phase.as_mut().unwrap().adapter_silent = true);
    assert_eq!(refusal(&f, "x"), RefusalCode::NotWatched);
}

#[test]
fn inserting_into_a_structured_harness_is_refused() {
    let r = can_insert(&facts(|_| {})).expect_err("no terminal");
    assert_eq!(r.code, RefusalCode::NoTerminal);
}

#[test]
fn a_structured_send_is_one_call_with_the_text_as_given() {
    let (mut s, mut e) = (Sender::new(), Fake::structured_fake());
    let body = "line one\nline two";
    assert_eq!(
        s.begin(&mut e, ID, body, SendOpts::default(), T0),
        SendStart::Pasted
    );
    assert_eq!(e.structured, vec![body.to_owned()]);
    assert!(e.writes.is_empty());
    assert_eq!(e.submitted, 1);
    // The flight is already over: another send is not Busy.
    assert!(!s.in_flight(ID));
    assert!(s.check(&e, ID, "x", GateMode::Send, T0).is_ok());
    // The ends are handed out on the next tick, and nothing else is armed.
    assert_eq!(s.next_deadline(), Some(T0));
    let ev = s.on_timer(&mut e, T0);
    assert_eq!(
        ev,
        vec![
            SendEvent::Submitted {
                harness_id: ID.into()
            },
            SendEvent::Finished {
                harness_id: ID.into()
            }
        ]
    );
    assert_eq!(s.next_deadline(), None);
    assert!(s.on_timer(&mut e, T0 + 60_000).is_empty());
    assert!(e.writes.is_empty());
    assert_eq!(e.structured.len(), 1);
}

#[test]
fn escape_is_stripped_but_newlines_are_kept() {
    let (mut s, mut e) = (Sender::new(), Fake::structured_fake());
    s.begin(&mut e, ID, "a\u{1b}[31m\nb", SendOpts::default(), T0);
    assert_eq!(e.structured, vec!["a[31m\nb".to_owned()]);
}

#[test]
fn a_failed_structured_send_refuses_like_a_failed_paste() {
    let (mut s, mut e) = (Sender::new(), Fake::structured_fake());
    e.structured_ok = false;
    let r = s.begin(&mut e, ID, "x", SendOpts::default(), T0);
    assert!(matches!(
        r,
        SendStart::Refused(ref r) if r.code == RefusalCode::NotReady
    ));
    assert_eq!(e.submitted, 0);
    assert!(!s.in_flight(ID));
    assert_eq!(s.next_deadline(), None);
}

fn mail_setup() -> (Mail, Sender, Fake) {
    let mut e = Fake::structured_fake();
    e.unread = Some(UnreadMail {
        count: 1,
        from: Vec::new(),
        notices: 0,
    });
    (Mail::new(), Sender::new(), e)
}

#[test]
fn a_nudge_goes_out_structured_and_settles_from_phase_evidence() {
    let (mut m, mut s, mut e) = mail_setup();
    m.automatic(&mut s, &mut e, ID, T0);
    assert_eq!(e.structured.len(), 1);
    assert!(e.writes.is_empty());
    assert_eq!(e.submitted, 1);
    s.on_timer(&mut e, T0);
    // A turn started: the settlement is confirmed, no recovery attempted.
    m.on_transition(
        &mut s,
        &mut e,
        ID,
        ActivityPhase::Waiting,
        ActivityPhase::Running,
        T0 + 1_000,
    );
    m.on_timer(&mut s, &mut e, T0 + NUDGE_SETTLE_MS + 1);
    assert_eq!(e.recovered, 0);
    assert_eq!(e.structured.len(), 1);
}

#[test]
fn a_nudge_with_no_turn_rolls_back_at_the_deadline() {
    let (mut m, mut s, mut e) = mail_setup();
    m.automatic(&mut s, &mut e, ID, T0);
    assert_eq!(e.structured.len(), 1);
    s.on_timer(&mut e, T0);
    // A second nudge is held back while the first settles.
    m.automatic(&mut s, &mut e, ID, T0 + 1_000);
    assert_eq!(e.structured.len(), 1);
    m.on_timer(&mut s, &mut e, T0 + NUDGE_SETTLE_MS);
    assert_eq!(e.recovered, 1);
}

#[test]
fn a_pty_claude_harness_is_untouched_by_the_structured_path() {
    let (mut s, mut e) = (
        Sender::new(),
        super::test_support::fake(HarnessKind::Claude),
    );
    s.begin(&mut e, ID, "hi", SendOpts::default(), T0);
    assert!(e.structured.is_empty());
    assert_eq!(e.writes, vec![b"hi".to_vec()]);
}
