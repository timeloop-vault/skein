//! Dispatcher tests for the harness-log, todos and agent-API groups (#794).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{AgentApiRequest, HarnessLogRequest, TodosRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;
use crate::transport::{DaemonLink, InProcessLink};

fn dispatcher() -> (TempDir, Dispatcher) {
    let data_dir = TempDir::new().unwrap();
    let d = test_dispatcher(data_dir.path());
    (data_dir, d)
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn todos_save_then_load_round_trips() {
    let (_data, d) = dispatcher();
    let empty = json_of(d.dispatch(Request::Todos(TodosRequest::Load), None).await);
    assert_eq!(empty, json!([]));
    let todos = vec![json!({"id": "a", "text": "one"}), json!({"id": "b"})];
    let saved = json_of(
        d.dispatch(
            Request::Todos(TodosRequest::Save {
                todos: todos.clone(),
            }),
            None,
        )
        .await,
    );
    assert_eq!(saved, Value::Null);
    let loaded = json_of(d.dispatch(Request::Todos(TodosRequest::Load), None).await);
    assert_eq!(loaded, Value::Array(todos));
}

#[tokio::test(flavor = "multi_thread")]
async fn harness_log_queries_on_an_empty_db_answer_empty_lists() {
    let (_data, d) = dispatcher();
    let events = json_of(
        d.dispatch(
            Request::HarnessLog(HarnessLogRequest::EventsByRoom {
                room_id: "r".into(),
                since_ms: 0,
                limit: 10,
            }),
            None,
        )
        .await,
    );
    assert_eq!(events, json!([]));
    let actions = json_of(
        d.dispatch(
            Request::HarnessLog(HarnessLogRequest::ActionsByRoomAndKind {
                room_id: "r".into(),
                kind: "plan_change".into(),
                since_ms: 0,
                limit: 10,
            }),
            None,
        )
        .await,
    );
    assert_eq!(actions, json!([]));
    let sizes = json_of(
        d.dispatch(
            Request::HarnessLog(HarnessLogRequest::ContextSizes {
                harness_ids: vec!["h".into()],
            }),
            None,
        )
        .await,
    );
    assert_eq!(sizes, json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn mail_summaries_on_an_empty_db() {
    let (_data, d) = dispatcher();
    let unread = json_of(
        d.dispatch(
            Request::AgentApi(AgentApiRequest::MailUnread {
                room_id: "r".into(),
                harness_id: "h".into(),
            }),
            None,
        )
        .await,
    );
    assert_eq!(unread["count"], json!(0), "{unread}");
    let last = json_of(
        d.dispatch(
            Request::AgentApi(AgentApiRequest::MailLastStatusByRoom),
            None,
        )
        .await,
    );
    assert_eq!(last, json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sync_agent_api_requests_complete_under_request_now() {
    let (_data, d) = dispatcher();
    let bound = d.agent_api.is_some();
    let link = InProcessLink::new(Arc::new(d));
    let now = |r| link.request_now(Request::AgentApi(r), None);

    let status = json_of(now(AgentApiRequest::Status));
    assert!(status.get("port").is_some(), "{status}");
    assert!(status.get("error").is_some(), "{status}");

    let err = now(AgentApiRequest::RequestComplete {
        id: "nope".into(),
        ok: Some(json!(1)),
        error: None,
    })
    .unwrap_err();
    if bound {
        assert_eq!(err, "unknown or expired agent request nope");
    } else {
        assert_eq!(err, "the agent API is not running");
    }
}
