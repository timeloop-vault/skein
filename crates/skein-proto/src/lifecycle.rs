//! What a running daemon reports about itself (#798). Pure data; the logic
//! lives in `skein-daemon`'s `lifecycle.rs`.

use serde::{Deserialize, Serialize};

use crate::harness_kind::HarnessKind;

/// One harness with a live process. The names are empty when the record is
/// no longer in the store.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RunningHarness {
    pub harness_id: String,
    pub room_id: String,
    pub room_name: String,
    pub harness_name: String,
    pub kind: HarnessKind,
}

/// A snapshot of the daemon: its process id and what is running in it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DaemonStatus {
    pub pid: u32,
    pub running: Vec<RunningHarness>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_status_is_camel_case_on_the_wire() {
        let status = DaemonStatus {
            pid: 4242,
            running: vec![RunningHarness {
                harness_id: "h1".to_owned(),
                room_id: "r1".to_owned(),
                room_name: "Room".to_owned(),
                harness_name: "Claude".to_owned(),
                kind: HarnessKind::Claude,
            }],
        };
        let wire = serde_json::to_value(&status).unwrap();
        assert_eq!(
            wire,
            json!({
                "pid": 4242,
                "running": [{
                    "harnessId": "h1",
                    "roomId": "r1",
                    "roomName": "Room",
                    "harnessName": "Claude",
                    "kind": "claude",
                }],
            })
        );
        let back: DaemonStatus = serde_json::from_value(wire).unwrap();
        assert_eq!(back, status);
    }

    #[test]
    fn an_empty_status_lists_nothing() {
        let wire = serde_json::to_value(DaemonStatus {
            pid: 1,
            running: Vec::new(),
        })
        .unwrap();
        assert_eq!(wire, json!({"pid": 1, "running": []}));
    }
}
