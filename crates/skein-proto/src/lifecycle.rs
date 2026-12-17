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
    /// The persistent daemon id (#976).
    #[serde(default)]
    pub daemon_id: String,
    /// Display only (#976).
    #[serde(default)]
    pub host_name: String,
    pub running: Vec<RunningHarness>,
}

/// One named perf span aggregate since the last read (#892): the wire
/// form of the daemon's `SpanSnapshot`. Times are microseconds.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SpanStat {
    pub count: u64,
    pub total_us: u64,
    pub max_us: u64,
    pub p50_us: u64,
    pub p95_us: u64,
}

/// A named span in a `PerfSpans` reply.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct NamedSpan {
    pub name: String,
    #[serde(flatten)]
    pub stat: SpanStat,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_status_is_camel_case_on_the_wire() {
        let status = DaemonStatus {
            pid: 4242,
            daemon_id: "d1".to_owned(),
            host_name: "box".to_owned(),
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
                "daemonId": "d1",
                "hostName": "box",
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
    fn a_named_span_is_flat_camel_case_on_the_wire() {
        let span = NamedSpan {
            name: "reviewDiscovery.batch".to_owned(),
            stat: SpanStat {
                count: 4,
                total_us: 20_400,
                max_us: 9_600,
                p50_us: 4_400,
                p95_us: 9_600,
            },
        };
        let wire = serde_json::to_value(&span).unwrap();
        assert_eq!(
            wire,
            json!({"name": "reviewDiscovery.batch", "count": 4, "totalUs": 20_400,
                "maxUs": 9_600, "p50Us": 4_400, "p95Us": 9_600})
        );
        let back: NamedSpan = serde_json::from_value(wire).unwrap();
        assert_eq!(back, span);
    }

    #[test]
    fn an_empty_status_lists_nothing() {
        let wire = serde_json::to_value(DaemonStatus {
            pid: 1,
            daemon_id: String::new(),
            host_name: String::new(),
            running: Vec::new(),
        })
        .unwrap();
        assert_eq!(
            wire,
            json!({"pid": 1, "daemonId": "", "hostName": "", "running": []})
        );
    }
}
