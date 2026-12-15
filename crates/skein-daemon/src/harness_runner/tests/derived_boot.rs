//! The derived argv (#752) against what the load-time normalisation leaves
//! in the store: no spawn path may depend on the load-time normalisation
//! having run, and the probe, launch-mode and port rules hold at the runner's
//! seams. Records from older versions through the real load: `old_records`.

use skein_proto::rooms::{LaunchMode, OpencodeVersion};

use super::*;
use crate::harness_kind::HarnessKind;
use crate::harness_runner::gates::SpawnPlan;

const SID: &str = "7f3c0a52-0000-4000-8000-000000000752";

fn sv(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|s| (*s).to_owned()).collect()
}

fn fx_with(h: Harness) -> Fx {
    let fx = Fx::new();
    fx.create(room("r1", &fx.work, vec![h]));
    fx
}

fn stored(fx: &Fx) -> Harness {
    fx.daemon.rooms.harness_record("r1", "h1").unwrap()
}

fn as_json(h: &Harness) -> Value {
    serde_json::to_value(h).unwrap()
}

#[test]
fn a_claude_record_resumes_whether_or_not_the_load_normalised_it() {
    // A record created in this process was never through the first-fill
    // normalisation; a stored one was (see `old_records`). Same argv.
    let record = || {
        harness(
            "h1",
            "claude",
            Some(sv(&["claude", "--session-id", SID])),
            Some(SID),
        )
    };
    let created = fx_with(record());
    let cold = Fx::new();
    cold.daemon
        .db
        .write_room_rows(&[room("r1", &cold.work, vec![record()])], &[], None)
        .unwrap();
    let cold = cold.restarted();
    crate::rooms::load_rooms(&cold.daemon.db, &cold.daemon.rooms).unwrap();

    for (fx, how) in [(&created, "created"), (&cold, "loaded")] {
        fx.runner().set_stand_in(shell_cmd());
        fx.runner().set_session_probe(Arc::new(|_| Ok(true)));
        assert_eq!(
            stored(fx).cmd,
            Some(sv(&["claude", "--session-id", SID])),
            "{how}: a Claude cmd and its session id stay as stored"
        );
        fx.ensure(false, None).unwrap();
        assert_eq!(
            fx.runner().spawned_argv(),
            vec![sv(&["claude", "--resume", SID])],
            "{how}"
        );
    }
}

#[test]
fn a_probe_error_keeps_the_id_but_never_resumes_it() {
    // #846: --resume on an id that was never written exits 1.
    let fx = fx_with(harness(
        "h1",
        "claude",
        Some(sv(&["claude", "--session-id", SID])),
        Some(SID),
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner()
        .set_session_probe(Arc::new(|_| Err("no store".to_owned())));
    let before = as_json(&stored(&fx));

    fx.ensure(false, None).unwrap();
    assert_eq!(
        fx.runner().spawned_argv(),
        vec![sv(&["claude", "--session-id", SID])]
    );
    assert_eq!(as_json(&stored(&fx)), before);
}

#[test]
fn opencode_v1_with_a_stale_id_starts_fresh_on_the_picked_port() {
    let fx = fx_with(harness(
        "h1",
        "opencode",
        Some(sv(&[
            "opencode",
            "--port",
            "4555",
            "--hostname",
            "127.0.0.1",
            "--session",
            "old",
        ])),
        Some("old"),
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.runner().set_port_picker(Arc::new(|| Ok(4777)));

    fx.ensure(false, None).unwrap();
    let argv = fx.runner().spawned_argv().pop().unwrap();
    assert_eq!(
        argv,
        sv(&["opencode", "--port", "4777", "--hostname", "127.0.0.1"])
    );
    assert!(!argv.iter().any(|a| a == "--session" || a == "--continue"));
    assert_eq!(stored(&fx).session_id, None);
}

/// Tested at `SpawnPlan::from_record`: a v2 spawn starts a sidecar, which the
/// stand-in cannot stand in for. The stored version does not decide the port
/// pick (it is only the last spawn's result); a v2 spawn drops it afterwards
/// (`reported_port`).
#[test]
fn opencode_v2_is_probed_like_any_other() {
    let fx = Fx::new();
    let mut h = harness(
        "h1",
        "opencode",
        Some(sv(&["opencode", "--port", "4555"])),
        Some("v2-sid"),
    );
    h.opencode_version = Some(OpencodeVersion {
        major: 2,
        version: "2.0.1".to_owned(),
    });
    let r = room("r1", &fx.work, vec![h.clone()]);
    let plan_with = |probe: &dyn Fn(&Harness) -> Result<bool, String>| {
        SpawnPlan::from_record(&r, &h, HarnessKind::Opencode, None, probe, &|| Ok(4777)).unwrap()
    };
    // Found: kept. Missing: dropped. Probe error: kept.
    let plan = plan_with(&|_| Ok(true));
    assert_eq!(plan.session_id.as_deref(), Some("v2-sid"));
    assert_eq!(plan.opencode_port, Some(4777));
    assert_eq!(plan_with(&|_| Ok(false)).session_id, None);
    let plan = plan_with(&|_| Err("boom".into()));
    assert_eq!(plan.session_id.as_deref(), Some("v2-sid"));
}

#[test]
fn a_v2_spawn_reports_no_port() {
    use super::super::gates::reported_port;
    assert_eq!(reported_port(Some(3), Some(4777)), None);
    assert_eq!(reported_port(None, Some(4777)), Some(4777));
    assert_eq!(reported_port(None, None), None);
}

#[test]
fn hermes_with_a_stale_id_starts_without_resume_and_drops_it() {
    let fx = fx_with(harness(
        "h1",
        "hermes",
        Some(sv(&["hermes", "--tui"])),
        Some("old"),
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));

    fx.ensure(false, None).unwrap();
    let argv = fx.runner().spawned_argv().pop().unwrap();
    assert!(!argv.iter().any(|a| a == "--resume"), "{argv:?}");
    assert_eq!(stored(&fx).session_id, None);
}

#[test]
fn expect_launch_is_compared_to_the_record() {
    let mut h = harness("h1", "claude", Some(shell_cmd()), None);
    h.launch = Some(LaunchMode::Shell { argv: shell_cmd() });
    let fx = fx_with(h);
    let ask = |expect_launch| {
        fx.runner().ensure_running(
            &EnsureRequest {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
                rows: 24,
                cols: 80,
                env_profile: None,
                restart: false,
                expect_cmd: None,
                expect_launch,
                run_shell: None,
                initiator: skein_proto::harness_started::StartInitiator::View,
            },
            None,
        )
    };
    // A shell record asked for as the tool, or as a different shell: stale.
    for wrong in [
        LaunchMode::Tool,
        LaunchMode::Shell {
            argv: sv(&["other"]),
        },
    ] {
        let err = ask(Some(wrong)).err().expect("refused");
        assert_eq!(err.code(), "stale_record");
        assert_eq!(fx.runner().spawned_argv().len(), 0);
    }
    let ok = ask(Some(LaunchMode::Shell { argv: shell_cmd() })).unwrap();
    assert!(ok.started);
    assert_eq!(fx.runner().spawned_argv(), vec![shell_cmd()]);
}

#[test]
fn a_tool_record_with_no_launch_accepts_an_expected_tool_and_refuses_a_shell() {
    let fx = fx_with(harness("h1", "byoh", Some(shell_cmd()), None));
    let ask = |expect_launch| {
        fx.runner().ensure_running(
            &EnsureRequest {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
                rows: 24,
                cols: 80,
                env_profile: None,
                restart: false,
                expect_cmd: None,
                expect_launch,
                run_shell: None,
                initiator: skein_proto::harness_started::StartInitiator::View,
            },
            None,
        )
    };
    let err = ask(Some(LaunchMode::Shell { argv: shell_cmd() }))
        .err()
        .expect("refused");
    assert_eq!(err.code(), "stale_record");
    assert!(ask(Some(LaunchMode::Tool)).unwrap().started);
}
