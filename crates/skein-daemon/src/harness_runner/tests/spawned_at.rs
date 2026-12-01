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
