//! A dialog opening and closing is published to the update stream (#938).

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use skein_proto::harness_update::HarnessUpdate;
use skein_proto::structured::StructuredStreamItem;

use super::super::stream::StructuredStream;
use super::support::*;
use crate::acp::PermissionOutcome;
use crate::harness_runner::StructuredPermissionSink;
use crate::stream_sink::StreamSink;

struct Collect(Arc<Mutex<Vec<StructuredStreamItem>>>);

impl StreamSink<StructuredStreamItem> for Collect {
    fn send(&self, item: StructuredStreamItem) -> Result<(), String> {
        self.0.lock().push(item);
        Ok(())
    }
}

/// A subscriber on the fixture's stream (which also creates the harness's
/// entry: publishing for an unknown harness is a no-op).
fn watch(stream: &Arc<StructuredStream>) -> Arc<Mutex<Vec<StructuredStreamItem>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let _ = stream.attach(H, Box::new(Collect(Arc::clone(&seen))));
    seen
}

/// The dialog events seen so far: `("request", id)` / `("resolved", id)`.
fn dialog_events(seen: &Mutex<Vec<StructuredStreamItem>>) -> Vec<(&'static str, Value)> {
    seen.lock()
        .iter()
        .filter_map(|item| match item {
            StructuredStreamItem::Update {
                update: HarnessUpdate::PermissionRequest { dialog },
                ..
            } => Some(("request", dialog.request_id.clone())),
            StructuredStreamItem::Update {
                update: HarnessUpdate::PermissionResolved { request_id },
                ..
            } => Some(("resolved", request_id.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn a_requested_dialog_is_published_with_its_content() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    fx.request(json!(1), "Bash", None);

    assert_eq!(dialog_events(&seen), [("request", json!(1))]);
    let items = seen.lock().clone();
    let Some(StructuredStreamItem::Update {
        update: HarnessUpdate::PermissionRequest { dialog },
        ..
    }) = items.last()
    else {
        panic!("a permission request update expected: {items:?}");
    };
    assert_eq!(dialog, &fx.perms.pending(H)[0]);
    assert_eq!(dialog.tool_name.as_deref(), Some("Bash"));
    assert_eq!(dialog.options.len(), 2);
}

#[test]
fn the_same_request_twice_is_published_once() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    fx.request(json!(1), "Bash", None);
    fx.request(json!(1), "Bash", None);
    assert_eq!(dialog_events(&seen), [("request", json!(1))]);
}

#[test]
fn an_answered_dialog_is_resolved_exactly_once() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    fx.request(json!(1), "Bash", None);
    fx.allow(&json!(1)).unwrap();
    // A second answer finds nothing and publishes nothing.
    assert!(fx.allow(&json!(1)).is_err());
    assert_eq!(
        dialog_events(&seen),
        [("request", json!(1)), ("resolved", json!(1))]
    );
}

#[test]
fn a_refused_answer_resolves_nothing() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    fx.request(json!(1), "Bash", None);
    let bad = PermissionOutcome::Selected("always".to_owned());
    assert!(fx.perms.answer(H, &json!(1), &bad).is_err());
    assert_eq!(dialog_events(&seen), [("request", json!(1))]);
}

#[test]
fn a_dialog_the_agent_withdraws_is_resolved_exactly_once() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    fx.request(json!(1), "Bash", None);
    fx.perms.cancelled(H, &json!(1));
    fx.perms.cancelled(H, &json!(1));
    fx.perms.cancelled(H, &json!(99));
    assert_eq!(
        dialog_events(&seen),
        [("request", json!(1)), ("resolved", json!(1))]
    );
}

#[test]
fn ending_the_session_resolves_every_pending_dialog_once() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    fx.request(json!(1), "Bash", None);
    fx.request(json!(2), "Edit", None);
    fx.perms.session_ended(H);
    fx.perms.session_ended(H);
    assert_eq!(
        dialog_events(&seen),
        [
            ("request", json!(1)),
            ("request", json!(2)),
            ("resolved", json!(1)),
            ("resolved", json!(2)),
        ]
    );
}

#[test]
fn ending_a_session_with_no_dialog_publishes_nothing() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    let before = seen.lock().len();
    fx.perms.session_ended(H);
    assert_eq!(seen.lock().len(), before);
}

#[test]
fn a_refused_request_publishes_nothing() {
    let fx = Fx::new();
    let seen = watch(&fx.stream);
    let before = seen.lock().len();
    *fx.backend.session.lock() = None;
    assert!(!fx.perms.requested(H, permission(json!(1), "Bash", None)));
    assert_eq!(seen.lock().len(), before);
}
