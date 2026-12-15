//! The spawn time the runner stamps on a spawn result (#848): a later ensure
//! of the running process returns the same value, so a view that only attaches
//! (a restart done by the reconcile) can still tell which rows predate it.

use super::*;

#[test]
fn a_reused_process_reports_the_spawn_time_of_the_spawn_that_made_it() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness(
            "h1",
            "opencode",
            Some(vec!["opencode".to_owned()]),
            None,
        )],
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.runner().set_port_picker(Arc::new(|| Ok(4777)));

    let before = crate::review::now_ms();
    let first = fx.ensure(false, None).unwrap();
    let after = crate::review::now_ms();
    assert!(first.started);
    let at = first.spawn.spawned_at_ms.expect("a spawn is stamped");
    assert!((u64::try_from(before).unwrap()..=u64::try_from(after).unwrap()).contains(&at));

    let second = fx.ensure(false, None).unwrap();
    assert!(!second.started);
    assert_eq!(second.spawn.spawned_at_ms, Some(at));
}

/// #854: the accessor a view's Claude attach reads, so the daemon settles
/// the replay by the process's spawn time and not by the client's flag.
#[test]
fn the_runner_reports_the_spawn_time_of_a_running_harness() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness(
            "h1",
            "opencode",
            Some(vec!["opencode".to_owned()]),
            None,
        )],
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.runner().set_port_picker(Arc::new(|| Ok(4777)));

    assert_eq!(fx.runner().spawned_at_ms("h1"), None);
    let first = fx.ensure(false, None).unwrap();
    assert_eq!(fx.runner().spawned_at_ms("h1"), first.spawn.spawned_at_ms);
    assert!(first.spawn.spawned_at_ms.is_some());
    assert_eq!(fx.runner().spawned_at_ms("nope"), None);
}

/// #854: a view's opencode attach rejoins only the server the runner spawned.
#[test]
fn opencode_target_reports_the_spawned_port_and_decides_rejoin() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness(
            "h1",
            "opencode",
            Some(vec!["opencode".to_owned()]),
            None,
        )],
    ));
    fx.runner().set_stand_in(shell_cmd());
    fx.runner().set_session_probe(Arc::new(|_| Ok(false)));
    fx.runner().set_port_picker(Arc::new(|| Ok(4777)));

    assert_eq!(fx.runner().opencode_target("h1"), None);
    fx.ensure(false, None).unwrap();
    let target = fx.runner().opencode_target("h1").unwrap();
    assert_eq!(target.port, Some(4777));
    assert_eq!(fx.runner().opencode_target("nope"), None);

    assert!(target.is_rejoin(4777, None));
    // #517: a TUI restarted from the post-exit shell is on a new port.
    assert!(!target.is_rejoin(4888, None));
    assert!(!target.is_rejoin(4777, Some(1)));
}

#[test]
fn a_v2_attach_rejoins_by_sidecar_generation() {
    use crate::harness_runner::OpencodeTarget;
    let t = OpencodeTarget {
        port: None,
        sidecar_generation: Some(3),
    };
    assert!(t.is_rejoin(0, Some(3)));
    assert!(!t.is_rejoin(0, Some(4)));
    assert!(!t.is_rejoin(0, None));
}
