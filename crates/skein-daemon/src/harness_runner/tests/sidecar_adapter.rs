//! #1199: the runner tells the phase machine whether the opencode adapter it
//! attaches listens to a sidecar, which the delivery gate reads.

use super::*;
use crate::harness_kind::HarnessKind;
use crate::harness_runner::adapters::AttachSpec;

/// The flag on a fresh record after the runner attached `h1`'s adapter.
fn flagged_after_attach(port: Option<u16>, sidecar_generation: Option<u64>) -> bool {
    let fx = Fx::new();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let _entered = runtime.enter();
    fx.daemon.phase.spawned("h1", "r1", false);
    // No sidecar is live, so the v2 subscribe fails after the phase machine
    // was told; the flag stays for the rest of the spawn.
    fx.runner().adapters.attach(&AttachSpec {
        harness_id: "h1",
        room_id: "r1",
        kind: HarnessKind::Opencode,
        cwd: "w",
        session_id: None,
        opencode_port: port,
        sidecar_generation,
        program: None,
        hermes_profile: None,
        hermes_hooks: false,
        fresh_process: true,
        runs_tool: true,
    });
    fx.daemon.phase.get("h1").unwrap().sidecar_adapter
}

#[test]
fn only_a_sidecar_attach_flags_the_record_as_a_sidecar_adapter() {
    assert!(flagged_after_attach(None, Some(3)), "v2 sidecar");
    assert!(!flagged_after_attach(Some(1), None), "v1 embedded server");
}
