//! Dispatcher tests for the phase and delivery groups (#794). The runner,
//! phase service and delivery worker behind them are a whole daemon with no
//! rooms (see `test_dispatcher`), so these cover the argument handling, the
//! reply shapes and the sync/async split, not the gate's rules (those are
//! `prompt_delivery`'s own tests).

use std::sync::Arc;

use serde_json::{Value, json};
use skein_proto::request::{DeliveryRequest, PhaseRequest};
use skein_proto::{Reply, Request, Response};
use tempfile::TempDir;

use super::Dispatcher;
use super::test_support::test_dispatcher;
use crate::db::test_support::fresh_db;
use crate::transport::{DaemonLink, InProcessLink};

fn dispatcher() -> (TempDir, TempDir, Dispatcher) {
    let (db_dir, db) = fresh_db();
    let data_dir = TempDir::new().unwrap();
    let d = test_dispatcher(db, data_dir.path());
    (db_dir, data_dir, d)
}

fn json_of(r: Response) -> Value {
    match r.unwrap() {
        Reply::Json(v) => v,
        Reply::Bytes(_) => panic!("bytes reply"),
    }
}

fn gate(mode: Value) -> Request {
    Request::Delivery(DeliveryRequest::GateCheck {
        harness_id: "nope".into(),
        body: Some("hi".into()),
        mode,
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phase_snapshot_of_an_empty_daemon_is_an_empty_list() {
    let (_db, _data, d) = dispatcher();
    let reply = json_of(
        d.dispatch(Request::Phase(PhaseRequest::Snapshot), None)
            .await,
    );
    assert_eq!(reply, json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_phase_input_for_an_unstored_harness_is_dropped_and_answers_null() {
    let (_db, _data, d) = dispatcher();
    let reply = json_of(
        d.dispatch(
            Request::Phase(PhaseRequest::Input {
                harness_id: "nope".into(),
                input: json!({"kind": "startFailed"}),
            }),
            None,
        )
        .await,
    );
    assert_eq!(reply, Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_phase_input_is_refused_like_a_bad_argument() {
    let (_db, _data, d) = dispatcher();
    let err = d
        .dispatch(
            Request::Phase(PhaseRequest::Input {
                harness_id: "h".into(),
                input: json!({"kind": "nonsense"}),
            }),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.starts_with("invalid args `input` for command `harness_phase_input`: "),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_gate_check_on_an_unknown_harness_answers_a_refusal() {
    let (_db, _data, d) = dispatcher();
    let reply = json_of(d.dispatch(gate(json!("send")), None).await);
    assert_eq!(reply["ok"], json!(false));
    assert!(reply["code"].is_string(), "{reply}");
    assert!(reply["reason"].is_string(), "{reply}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_gate_mode_is_refused_like_a_bad_argument() {
    let (_db, _data, d) = dispatcher();
    let err = d.dispatch(gate(json!("sideways")), None).await.unwrap_err();
    assert!(
        err.starts_with("invalid args `mode` for command `harness_gate_check`: "),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_send_commands_share_the_refusal_shape() {
    let (_db, _data, d) = dispatcher();
    let send = json_of(
        d.dispatch(
            Request::Delivery(DeliveryRequest::SendPrompt {
                harness_id: "nope".into(),
                body: "hi".into(),
            }),
            None,
        )
        .await,
    );
    let mail = json_of(
        d.dispatch(
            Request::Delivery(DeliveryRequest::MailDeliverNow {
                harness_id: "nope".into(),
            }),
            None,
        )
        .await,
    );
    assert_eq!(send["ok"], json!(false));
    assert_eq!(mail["ok"], json!(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_client_draft_is_refused_like_a_bad_argument() {
    let (_db, _data, d) = dispatcher();
    let err = d
        .dispatch(
            Request::Delivery(DeliveryRequest::ClientFacts {
                harness_id: "h".into(),
                draft: json!({"reason": "no held flag"}),
                user_input_seq: 0,
                report: 1,
            }),
            None,
        )
        .await
        .unwrap_err();
    assert!(
        err.starts_with("invalid args `draft` for command `harness_client_facts`: "),
        "{err}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_sync_requests_complete_under_request_now() {
    let (_db, _data, d) = dispatcher();
    let link = InProcessLink::new(Arc::new(d));
    let now = |r| link.request_now(Request::Delivery(r), None);

    let held = json_of(now(DeliveryRequest::MailHeldSnapshot));
    assert_eq!(held["harnessIds"], json!([]));
    assert!(held["seq"].is_u64(), "{held}");

    let facts = json_of(now(DeliveryRequest::ClientFacts {
        harness_id: "h".into(),
        draft: json!({"held": true, "reason": "typing"}),
        user_input_seq: 2,
        report: 1,
    }));
    assert_eq!(facts, Value::Null);
}
