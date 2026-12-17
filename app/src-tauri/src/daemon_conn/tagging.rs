//! Naming the daemon on every event forwarded from it (#985).
//!
//! With more than one daemon connected, an event name alone does not say
//! whose room or harness it is about. Each connection's sink adds a
//! top-level `"daemon": "<daemonId>"` to the payload before it reaches the
//! app's event sink. A payload that is not a JSON object passes through
//! untouched.

use serde_json::Value;
use skein_daemon::event_sink::{EventSink, SharedEventSink, Stamped};

/// The key every forwarded event gets.
pub(super) const DAEMON_KEY: &str = "daemon";

/// Wraps one connection's sink.
pub(super) struct DaemonTagged {
    pub(super) inner: SharedEventSink,
    pub(super) daemon: String,
}

impl DaemonTagged {
    fn tag(&self, payload: String) -> String {
        tag_payload(&self.daemon, payload)
    }
}

/// `payload` with `"daemon": daemon` set when it is a JSON object; a
/// `daemon` key the daemon wrote itself is replaced.
pub(super) fn tag_payload(daemon: &str, payload: String) -> String {
    match serde_json::from_str::<Value>(&payload) {
        Ok(Value::Object(mut object)) => {
            object.insert(DAEMON_KEY.to_owned(), Value::String(daemon.to_owned()));
            Value::Object(object).to_string()
        }
        _ => payload,
    }
}

impl EventSink for DaemonTagged {
    fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
        self.inner.emit_json(event, self.tag(payload))
    }

    fn current_seq(&self) -> u64 {
        self.inner.current_seq()
    }

    fn stamp_json(&self, event: &str, payload: String) -> Stamped {
        self.inner.stamp_json(event, self.tag(payload))
    }

    /// Already tagged by `stamp_json`.
    fn deliver_json(&self, event: &str, stamped: Stamped) -> Result<(), String> {
        self.inner.deliver_json(event, stamped)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use parking_lot::Mutex;
    use serde_json::json;

    use super::*;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(String, String)>>);

    impl EventSink for Recorder {
        fn emit_json(&self, event: &str, payload: String) -> Result<(), String> {
            self.0.lock().push((event.to_owned(), payload));
            Ok(())
        }

        fn current_seq(&self) -> u64 {
            7
        }
    }

    fn rig() -> (Arc<Recorder>, DaemonTagged) {
        let recorder = Arc::new(Recorder::default());
        let tagged = DaemonTagged {
            inner: Arc::clone(&recorder) as SharedEventSink,
            daemon: "d1".to_owned(),
        };
        (recorder, tagged)
    }

    fn last(recorder: &Recorder) -> Value {
        let (_, payload) = recorder.0.lock().last().cloned().unwrap();
        serde_json::from_str(&payload).unwrap()
    }

    #[test]
    fn objects_get_the_daemon_and_keep_their_fields() {
        let (recorder, tagged) = rig();
        tagged
            .emit_json("e", r#"{"seq":3,"roomId":"r"}"#.into())
            .unwrap();
        assert_eq!(
            last(&recorder),
            json!({"seq": 3, "roomId": "r", "daemon": "d1"})
        );
    }

    #[test]
    fn a_daemon_key_of_the_payload_is_replaced() {
        let (recorder, tagged) = rig();
        tagged
            .emit_json("e", r#"{"daemon":"other"}"#.into())
            .unwrap();
        assert_eq!(last(&recorder), json!({"daemon": "d1"}));
    }

    #[test]
    fn other_payloads_pass_through_untouched() {
        let (recorder, tagged) = rig();
        for payload in ["[1,2]", "\"text\"", "null", "not json"] {
            tagged.emit_json("e", payload.to_owned()).unwrap();
            assert_eq!(recorder.0.lock().last().unwrap().1, payload);
        }
    }

    #[test]
    fn the_two_step_emit_and_the_seq_still_forward() {
        let (recorder, tagged) = rig();
        assert_eq!(tagged.current_seq(), 7);
        let stamped = tagged.stamp_json("e", r#"{"a":1}"#.into());
        tagged.deliver_json("e", stamped).unwrap();
        assert_eq!(last(&recorder), json!({"a": 1, "daemon": "d1"}));
    }
}
