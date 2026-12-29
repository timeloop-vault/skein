//! `structured.questions` and `questionAnswer` (#1169) through the
//! dispatcher, over the daemon's own question store, runner and delivery
//! worker with the fake launcher: the question the fake session raises is the
//! one the requests list and answer, and the send gate holds while it is open.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use skein_proto::request::StructuredRequest;
use skein_proto::structured::{QuestionAnswer, QuestionReply};
use skein_proto::{Reply, Request};

use super::*;
use crate::acp::ElicitationRequest;
use crate::db::HarnessMessageRow;
use crate::dispatch::{Dispatcher, RequestContext};
use crate::harness_events_claude::ClaudeEvent;
use crate::prompt_delivery::RefusalCode;

/// One single-choice `AskUserQuestion` between A and B.
fn form(id: u64) -> ElicitationRequest {
    let mut request: ElicitationRequest = serde_json::from_value(json!({
        "toolCallId": format!("toolu_{id}"),
        "message": "Which?",
        "requestedSchema": {"properties": {
            "question_0": {"type": "string", "oneOf": [{"const": "A"}, {"const": "B"}]},
        }},
    }))
    .unwrap();
    request.id = json!(id);
    request
}

fn list(harness_id: &str) -> Request {
    Request::Structured(StructuredRequest::Questions {
        harness_id: Some(harness_id.to_owned()),
    })
}

fn every() -> Request {
    Request::Structured(StructuredRequest::Questions { harness_id: None })
}

fn answer(harness_id: &str, question_id: &str, outcome: QuestionAnswer) -> Request {
    Request::Structured(StructuredRequest::QuestionAnswer {
        harness_id: harness_id.to_owned(),
        question_id: question_id.to_owned(),
        outcome,
    })
}

fn chosen(label: &str) -> QuestionAnswer {
    QuestionAnswer::Answered {
        answers: vec![QuestionReply {
            selected: vec![label.to_owned()],
            text: None,
        }],
    }
}

/// A started structured `h1` with the questions `ids` open.
fn asked(ids: &[u64]) -> (Fx, Arc<FakeState>, Arc<Dispatcher>) {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    for &id in ids {
        assert!(state.events(0).elicitation_requested(&form(id)));
    }
    let d = Arc::new(Dispatcher::from_daemon(&fx.daemon));
    (fx, state, d)
}

async fn listed(d: &Arc<Dispatcher>, context: RequestContext, request: Request) -> Vec<Value> {
    let Reply::Json(v) = d.dispatch_with(context, request, None).await.unwrap() else {
        panic!("bytes reply");
    };
    v.as_array().unwrap().clone()
}

/// The question ids of `h1`'s open questions.
async fn open_ids(d: &Arc<Dispatcher>) -> Vec<String> {
    listed(d, RequestContext::local(None), list("h1"))
        .await
        .iter()
        .map(|q| q["id"].as_str().unwrap().to_owned())
        .collect()
}

fn sent(state: &FakeState) -> Vec<(Value, ElicitationOutcome)> {
    state.handle(0).elicitations.lock().clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_is_listed_answered_and_declined_once() {
    let (_fx, state, d) = asked(&[1, 2]);
    let ids = open_ids(&d).await;
    let [first, second] = &ids[..] else {
        panic!("two questions: {ids:?}");
    };

    let err = d
        .dispatch(answer("h1", first, chosen("C")), None)
        .await
        .unwrap_err();
    assert!(err.starts_with("invalid_answer: "), "{err}");
    assert_eq!(sent(&state).len(), 0);
    assert_eq!(open_ids(&d).await, ids);

    d.dispatch(answer("h1", first, chosen("B")), None)
        .await
        .unwrap();
    d.dispatch(answer("h1", second, QuestionAnswer::Declined), None)
        .await
        .unwrap();
    assert_eq!(
        sent(&state),
        [
            (
                json!(1),
                ElicitationOutcome::Accept {
                    content: json!({"question_0": "B"})
                }
            ),
            (json!(2), ElicitationOutcome::Decline),
        ]
    );
    assert_eq!(open_ids(&d).await.len(), 0);

    let err = d
        .dispatch(answer("h1", first, chosen("A")), None)
        .await
        .unwrap_err();
    assert!(err.starts_with("already_answered: "), "{err}");
    let err = d
        .dispatch(answer("h1", "q_9", chosen("A")), None)
        .await
        .unwrap_err();
    assert!(err.starts_with("unknown_request: "), "{err}");
    assert_eq!(sent(&state).len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_and_a_pty_harness_are_refused() {
    let (fx, _state, d) = asked(&[]);
    for request in [list("ghost"), answer("ghost", "q_1", chosen("A"))] {
        let err = d.dispatch(request, None).await.unwrap_err();
        assert!(err.starts_with("unknown_harness: "), "{err}");
    }
    front_end(&fx, FrontEnd::Pty);
    for request in [list("h1"), answer("h1", "q_1", chosen("A"))] {
        let err = d.dispatch(request, None).await.unwrap_err();
        assert!(err.starts_with("not_structured: "), "{err}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_paired_device_lists_and_answers_and_a_peer_daemon_may_not() {
    let (_fx, state, d) = asked(&[1]);
    let id = open_ids(&d).await.remove(0);
    let peer = || RequestContext::peer(Some(1), "peer".to_owned(), None);
    for request in [list("h1"), every(), answer("h1", &id, chosen("A"))] {
        let r = d.dispatch_with(peer(), request, None).await;
        assert_eq!(r, Err("peer_scope".to_owned()));
    }
    assert_eq!(sent(&state).len(), 0);

    let remote = || RequestContext::remote(None, "dev1".to_owned());
    assert_eq!(listed(&d, remote(), list("h1")).await[0]["id"], json!(id));
    d.dispatch_with(remote(), answer("h1", &id, chosen("A")), None)
        .await
        .unwrap();
    assert_eq!(
        sent(&state),
        [(
            json!(1),
            ElicitationOutcome::Accept {
                content: json!({"question_0": "A"})
            }
        )]
    );
}

/// A second room `r2` in `cwd` with a started structured `h2`, its question
/// open beside `h1`'s.
fn asked_in_two_rooms(cwd: &Path) -> (Fx, Arc<Dispatcher>) {
    let (fx, state) = structured_fixture();
    fx.create(room(
        "r2",
        cwd,
        vec![harness(
            "h2",
            "claude",
            Some(vec!["claude".to_owned()]),
            None,
        )],
    ));
    exec(
        &fx,
        RoomCommand::SetHarnessFrontEnd {
            room_id: "r2".to_owned(),
            harness_id: "h2".to_owned(),
            front_end: FrontEnd::Structured,
        },
    );
    fx.runner().reconcile_now();
    assert_eq!(state.starts(), 2);
    for n in 0..2 {
        // Both adapter sessions count their requests from 0.
        assert!(state.events(n).elicitation_requested(&form(0)));
    }
    fx.daemon.rooms.flush().unwrap();
    let d = Arc::new(Dispatcher::from_daemon(&fx.daemon));
    (fx, d)
}

fn places(questions: &[Value]) -> Vec<(String, String)> {
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let mut places: Vec<_> = questions
        .iter()
        .map(|q| (text(&q["harnessId"]), text(&q["roomId"])))
        .collect();
    places.sort();
    places
}

fn pair(harness: &str, room: &str) -> (String, String) {
    (harness.to_owned(), room.to_owned())
}

#[tokio::test(flavor = "multi_thread")]
async fn the_host_wide_list_holds_every_harness_in_order_with_its_ids() {
    let other = tempfile::TempDir::new().unwrap();
    let (_fx, d) = asked_in_two_rooms(other.path());
    let remote = RequestContext::remote(None, "dev1".to_owned());
    for context in [RequestContext::local(None), remote] {
        let all = listed(&d, context, every()).await;
        assert_eq!(places(&all), [pair("h1", "r1"), pair("h2", "r2")]);
        let order: Vec<_> = all
            .iter()
            .map(|q| (q["openedAtMs"].as_i64(), q["id"].as_str()))
            .collect();
        assert!(order.is_sorted(), "{order:?}");
    }
}

/// A room folder that is a filesystem root is no part of the remote scope.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_remote_device_sees_only_the_questions_of_rooms_in_its_scope() {
    let (_fx, d) = asked_in_two_rooms(Path::new("/"));
    let all = listed(&d, RequestContext::local(None), every()).await;
    assert_eq!(places(&all), [pair("h1", "r1"), pair("h2", "r2")]);
    let remote = RequestContext::remote(None, "dev1".to_owned());
    let seen = listed(&d, remote, every()).await;
    assert_eq!(places(&seen), [pair("h1", "r1")]);
}

fn mail(fx: &Fx) {
    fx.daemon
        .db
        .insert_harness_message(&HarnessMessageRow {
            id: "m1".to_owned(),
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            from_room_id: "r2".to_owned(),
            body: "hello".to_owned(),
            created_ms: 1,
            ..Default::default()
        })
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_question_holds_back_prompts_and_mail_until_it_is_answered() {
    let (fx, state) = structured_fixture();
    fx.runner().reconcile_now();
    // The fixture has no resource bundle; a real start injects the tools.
    fx.daemon.phase.spawned("h1", "r1", true);
    fx.daemon.phase.claude_attached("h1");
    let delivery = fx.daemon.delivery.clone();
    let claude = |event| fx.daemon.phase.claude_event("h1", &event);
    claude(ClaudeEvent::AssistantTurn);
    assert!(state.events(0).elicitation_requested(&form(1)));
    assert_eq!(phase(&fx), Some(ActivityPhase::Permission));
    let view = crate::harness_phase::stream::PhaseView::from(&fx.daemon.phase.get("h1").unwrap());
    assert!(view.question, "what makes a client say \"has a question\"");

    // A typed or queued prompt, then mail and its "deliver now".
    let refused = delivery
        .send_manual("h1", "fix it", Vec::new())
        .unwrap_err();
    assert_eq!(refused.code, RefusalCode::Permission);
    assert_eq!(refused.reason, "the harness is waiting on a question");
    mail(&fx);
    delivery.notify(crate::prompt_delivery::DeliveryEvent::MailChanged {
        harness_id: "h1".to_owned(),
    });
    let refused = delivery.deliver_now("h1").unwrap_err();
    assert_eq!(refused.code, RefusalCode::Permission);
    assert_eq!(state.handle(0).prompts.lock().len(), 0);

    let d = Arc::new(Dispatcher::from_daemon(&fx.daemon));
    let id = open_ids(&d).await.remove(0);
    d.dispatch(answer("h1", &id, chosen("A")), None)
        .await
        .unwrap();
    assert_eq!(phase(&fx), Some(ActivityPhase::Running));
    claude(ClaudeEvent::AwaitingPrompt);

    let deadline = Instant::now() + Duration::from_secs(10);
    while state.handle(0).prompts.lock().is_empty() {
        assert!(Instant::now() < deadline, "the held mail was not nudged");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(state.handle(0).prompts.lock().len(), 1);
}
