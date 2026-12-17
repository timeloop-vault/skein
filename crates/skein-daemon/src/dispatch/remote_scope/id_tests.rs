//! `invalid_id` (#982): an id that becomes a file name is refused before any
//! handler runs, for every request that carries one.

// The helpers take the json! literal at each call site by value.
#![allow(clippy::needless_pass_by_value)]

use serde_json::{Value, json};

use super::claims::{Claim, check_id, claims};
use super::family_tests::{env, group, remote, request, s};

const UUID: &str = "3f2b8c1e-5d4a-4e7b-9c10-0a1b2c3d4e5f";
const BAD: [&str; 5] = ["..\\..\\x", "../x", "..", "a:b", "a\0b"];

fn harness(id: &str, cwd: &str, extra: Value) -> Value {
    let mut h = json!({"id": id, "kind": "shell", "name": "sh", "status": "idle",
                       "model": "", "tokens": "", "cwd": cwd});
    h.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    h
}

fn execute(cmd: Value) -> Value {
    json!({"group": "rooms", "request": {"type": "execute", "clientId": "c", "commands": [cmd]}})
}

/// Every request that carries an id that becomes a file name, built with `v`
/// as that id, and one with a folder under `cwd`.
fn table(v: &str, cwd: &str) -> Vec<(&'static str, Value)> {
    let room = json!({"id": "r", "name": "r", "task": "", "status": "idle", "badge": 0,
        "harnesses": [harness("h", cwd, json!({"sessionId": v}))],
        "activeHarnessId": "", "cwd": cwd});
    let room_profile = json!({"id": "r", "name": "r", "task": "", "status": "idle", "badge": 0,
        "harnesses": [harness("h", cwd, json!({"hermesProfile": v}))],
        "activeHarnessId": "", "cwd": cwd});
    vec![
        (
            "resume.claudeSessionExists",
            group("resume", "claudeSessionExists", json!({"id": v})),
        ),
        (
            "resume.opencodeSessionExists",
            group(
                "resume",
                "opencodeSessionExists",
                json!({"id": v, "v2": null}),
            ),
        ),
        (
            "resume.hermesSessionExists id",
            group(
                "resume",
                "hermesSessionExists",
                json!({"id": v, "profile": null}),
            ),
        ),
        (
            "resume.hermesSessionExists profile",
            group(
                "resume",
                "hermesSessionExists",
                json!({"id": UUID, "profile": v}),
            ),
        ),
        (
            "resume.claudeTranscriptStat",
            group(
                "resume",
                "claudeTranscriptStat",
                json!({"sessionId": v, "cwd": cwd}),
            ),
        ),
        (
            "resume.hermesClaimSession claimed",
            group(
                "resume",
                "hermesClaimSession",
                json!({"cwd": cwd, "harnessId": "h", "pending": [], "claimed": [v],
                       "localMinusUtcMinutes": 0, "profile": null}),
            ),
        ),
        (
            "resume.hermesClaimSession profile",
            group(
                "resume",
                "hermesClaimSession",
                json!({"cwd": cwd, "harnessId": "h", "pending": [], "claimed": [],
                       "localMinusUtcMinutes": 0, "profile": v}),
            ),
        ),
        (
            "harnessEvents.claudeAttach",
            group(
                "harnessEvents",
                "claudeAttach",
                json!({"harnessId": "h", "roomId": "r", "sessionId": v, "cwd": cwd,
                       "freshProcess": true}),
            ),
        ),
        (
            "harnessEvents.opencodeAttach",
            group(
                "harnessEvents",
                "opencodeAttach",
                json!({"harnessId": "h", "roomId": "r", "cwd": cwd, "port": 1,
                       "sessionId": v, "sidecarGeneration": null}),
            ),
        ),
        (
            "runner.sessionReport capture",
            group(
                "runner",
                "sessionReport",
                json!({"roomId": "r", "harnessId": "h",
                       "report": {"mode": "capture", "sessionId": v}}),
            ),
        ),
        (
            "runner.sessionReport replace",
            group(
                "runner",
                "sessionReport",
                json!({"roomId": "r", "harnessId": "h",
                       "report": {"mode": "replace", "sessionId": v}}),
            ),
        ),
        (
            "hermesActions.attach session",
            group(
                "hermesActions",
                "attach",
                json!({"harnessId": "h", "roomId": "r", "sessionId": v,
                       "hermesProfile": null, "resumed": null}),
            ),
        ),
        (
            "hermesActions.attach profile",
            group(
                "hermesActions",
                "attach",
                json!({"harnessId": "h", "roomId": "r", "sessionId": UUID,
                       "hermesProfile": v, "resumed": null}),
            ),
        ),
        (
            "hermesProfile.entryPreview",
            group("hermesProfile", "entryPreview", json!({"profile": v})),
        ),
        (
            "hermesProfile.inject",
            group("hermesProfile", "inject", json!({"profile": v})),
        ),
        (
            "rooms.createRoom sessionId",
            execute(json!({"type": "createRoom", "room": room})),
        ),
        (
            "rooms.createRoom hermesProfile",
            execute(json!({"type": "createRoom", "room": room_profile})),
        ),
        (
            "rooms.addHarness sessionId",
            execute(json!({"type": "addHarness", "roomId": "r",
                           "harness": harness("h2", cwd, json!({"sessionId": v}))})),
        ),
        (
            "rooms.addHarness hermesProfile",
            execute(json!({"type": "addHarness", "roomId": "r",
                           "harness": harness("h2", cwd, json!({"hermesProfile": v}))})),
        ),
        (
            "rooms.addHarness shellClaim",
            execute(json!({"type": "addHarness", "roomId": "r",
                           "harness": harness("h2", cwd, json!({"shellClaim": {"sessionId": v}}))})),
        ),
        (
            "rooms.patchHarness hermesProfile",
            execute(
                json!({"type": "patchHarness", "roomId": "r", "harnessId": "h",
                           "expectedRevision": 1, "fields": {"hermesProfile": v}}),
            ),
        ),
        (
            "rooms.setShellClaim",
            execute(
                json!({"type": "setShellClaim", "roomId": "r", "harnessId": "h",
                           "sessionId": v}),
            ),
        ),
    ]
}

#[tokio::test(flavor = "multi_thread")]
async fn every_id_that_becomes_a_file_name_is_refused() {
    let e = env();
    let ws = s(&e.root);
    for bad in BAD {
        for (name, req) in table(bad, &ws) {
            let r = remote(&e.d, req).await;
            assert_eq!(r.unwrap_err(), "invalid_id", "{name} {bad:?}");
        }
    }
    // Nothing the room commands would have stored exists.
    assert!(e.d.rooms.rooms().is_empty());
}

#[test]
fn a_normal_id_makes_no_gate_refusal() {
    let tmp = tempfile::TempDir::new().unwrap();
    let ws = s(tmp.path());
    for (name, req) in table(UUID, &ws) {
        let claims = claims(&request(req)).unwrap();
        let ids = claims.iter().filter(|c| matches!(c, Claim::Id(_))).count();
        assert!(ids >= 1, "{name}: no Id claim");
        for c in claims {
            if let Claim::Id(id) = c {
                assert_eq!(check_id(&id), Ok(()), "{name}");
            }
        }
    }
    for ok in ["ses_01HZX", "20260101_120000_ab12cd", "work-profile", "a.b"] {
        assert_eq!(check_id(ok), Ok(()), "{ok}");
    }
}
