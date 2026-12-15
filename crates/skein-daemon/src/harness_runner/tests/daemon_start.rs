//! The daemon starts every open room's harnesses with no client attached
//! (#759), and does not start one whose stored agent is gone.

use std::sync::Arc;

use super::{Fx, claude_stand_in, harness, room, shell_cmd, wait_until};
use crate::agents::{AgentDto, AgentListDto};

const EXISTING: &str = "11111111-1111-4111-8111-111111111111";

fn listing(agents: &[&str], degraded: Option<&str>) -> AgentListDto {
    AgentListDto {
        agents: agents
            .iter()
            .map(|a| AgentDto {
                name: (*a).to_owned(),
                description: None,
                tools: None,
                model: None,
                source: "user".to_owned(),
                plugin: None,
                allows_review_tools: true,
            })
            .collect(),
        degraded: degraded.map(str::to_owned),
        unsupported: false,
    }
}

/// An open room with two Claude harnesses (`h1` has a stored session the
/// probe says exists, `h2` has none) and an archived room with `h3`. The
/// stand-in shell plays every one of them.
fn fixture() -> Fx {
    let fx = Fx::new();
    let h1 = claude_stand_in(&fx, shell_cmd(), EXISTING);
    // Only `h1`'s session exists.
    fx.runner()
        .set_session_probe(Arc::new(|h| Ok(h.session_id.as_deref() == Some(EXISTING))));
    let h2 = harness("h2", "claude", Some(vec!["claude".to_owned()]), None);
    fx.create(room("r1", &fx.work, vec![h1, h2]));
    let h3 = harness("h3", "claude", Some(vec!["claude".to_owned()]), None);
    let mut archived = room("r2", &fx.work, vec![h3]);
    archived.archived = Some(1);
    fx.create(archived);
    fx
}

fn running(fx: &Fx, id: &str) -> bool {
    fx.runner().pty_id(id).is_some()
}

#[test]
fn starting_the_daemon_runs_the_open_rooms_harnesses_with_no_client() {
    let fx = fixture();
    fx.runner().pause_worker(false);
    fx.daemon.start_rooms().unwrap();

    assert!(
        wait_until(|| running(&fx, "h1") && running(&fx, "h2")),
        "both open harnesses start"
    );
    let argv = fx.runner().spawned_argv();
    assert_eq!(argv.len(), 2, "{argv:?}");
    let resumed: Vec<_> = argv
        .iter()
        .filter(|a| a.iter().any(|p| p == "--resume"))
        .collect();
    assert_eq!(
        resumed.len(),
        1,
        "only the stored session resumes: {argv:?}"
    );
    assert_eq!(resumed[0], &vec!["claude", "--resume", EXISTING]);
    assert!(
        argv.iter().any(|a| a.iter().any(|p| p == "--session-id")),
        "the other one is fresh: {argv:?}"
    );
    assert!(!running(&fx, "h3"), "an archived room's harness stays down");
}

#[test]
fn a_cold_daemon_over_stored_rows_starts_the_open_rooms_harnesses() {
    // The rows exist in sqlite; the new daemon's store was never loaded.
    let fx = fixture().restarted();
    fx.runner().set_stand_in(shell_cmd());
    fx.runner()
        .set_session_probe(Arc::new(|h| Ok(h.session_id.as_deref() == Some(EXISTING))));
    fx.runner().pause_worker(false);
    fx.daemon.start_rooms().unwrap();

    assert!(
        wait_until(|| running(&fx, "h1") && running(&fx, "h2")),
        "both open harnesses start"
    );
    let argv = fx.runner().spawned_argv();
    assert_eq!(argv.len(), 2, "{argv:?}");
    assert!(
        argv.contains(&vec![
            "claude".to_owned(),
            "--resume".to_owned(),
            EXISTING.to_owned()
        ]),
        "the stored session resumes: {argv:?}"
    );
    assert!(
        argv.iter().any(|a| a.iter().any(|p| p == "--session-id")),
        "the other one is fresh: {argv:?}"
    );
    assert!(!running(&fx, "h3"), "an archived room's harness stays down");
}

#[test]
fn a_second_start_and_a_client_load_start_nothing_new() {
    let fx = fixture();
    fx.runner().pause_worker(false);
    fx.daemon.start_rooms().unwrap();
    assert!(wait_until(|| running(&fx, "h1") && running(&fx, "h2")));

    fx.daemon.start_rooms().unwrap();
    fx.daemon
        .rooms_loader
        .load_rooms(&fx.daemon.db, &fx.daemon.rooms)
        .unwrap();
    // A pass of the worker after the pokes; `reconcile_now` is the same pass
    // on this thread, so when it returns the worker's has had its chance.
    fx.runner().reconcile_now();
    std::thread::sleep(std::time::Duration::from_millis(300));
    fx.runner().reconcile_now();
    assert_eq!(fx.runner().spawned_argv().len(), 2);
    assert!(!running(&fx, "h3"));
}

#[test]
fn a_stored_agent_the_cli_no_longer_lists_is_not_started() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    let mut gone = harness("h1", "claude", Some(vec!["claude".to_owned()]), None);
    gone.agent = Some("ghost".to_owned());
    fx.create(room("r1", &fx.work, vec![gone]));
    let asked = Arc::new(parking_lot::Mutex::new(0usize));
    let counted = Arc::clone(&asked);
    fx.runner().set_agent_lister(Arc::new(move |_, _| {
        *counted.lock() += 1;
        listing(&["reviewer"], None)
    }));

    fx.runner().reconcile_now();
    assert!(!running(&fx, "h1"));
    // The refusal is an applied attempt: it is not retried until the spec
    // changes.
    fx.runner().reconcile_now();
    assert!(!running(&fx, "h1"));
    assert_eq!(fx.runner().spawned_argv().len(), 0);
    assert_eq!(*asked.lock(), 1, "the second pass has nothing to start");
}

#[test]
fn an_unverified_or_listed_agent_is_started_and_the_listing_is_shared() {
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    let mut a = harness("h1", "claude", Some(vec!["claude".to_owned()]), None);
    a.agent = Some("ghost".to_owned());
    let mut b = harness("h2", "claude", Some(vec!["claude".to_owned()]), None);
    b.agent = Some("reviewer".to_owned());
    fx.create(room("r1", &fx.work, vec![a, b]));
    let asked = Arc::new(parking_lot::Mutex::new(0usize));
    let counted = Arc::clone(&asked);
    // Degraded: absence proves nothing, so `ghost` still starts.
    fx.runner().set_agent_lister(Arc::new(move |_, _| {
        *counted.lock() += 1;
        listing(&["reviewer"], Some("cli unavailable"))
    }));

    fx.runner().reconcile_now();
    assert!(running(&fx, "h1") && running(&fx, "h2"));
    assert_eq!(*asked.lock(), 1, "one listing for the kind and folder");
}

#[test]
fn a_restart_of_a_running_harness_whose_agent_vanished_still_replaces_the_process() {
    use skein_proto::room_commands::RoomCommand;
    let fx = Fx::new();
    let mut h = claude_stand_in(&fx, shell_cmd(), EXISTING);
    h.agent = Some("ghost".to_owned());
    fx.create(room("r1", &fx.work, vec![h]));
    fx.runner()
        .set_agent_lister(Arc::new(|_, _| listing(&["ghost"], None)));
    fx.runner().reconcile_now();
    let first = fx.runner().pty_id("h1").expect("started");

    // The agent vanishes while the harness runs; then it is restarted.
    fx.runner()
        .set_agent_lister(Arc::new(|_, _| listing(&["reviewer"], None)));
    let out = fx
        .daemon
        .rooms
        .execute(
            "test",
            vec![RoomCommand::RestartHarness {
                room_id: "r1".to_owned(),
                harness_id: "h1".to_owned(),
            }],
        )
        .unwrap();
    assert!(out.refused.is_empty(), "{:?}", out.refused);
    fx.runner().reconcile_now();
    let second = fx.runner().pty_id("h1").expect("still running");
    assert_ne!(first, second, "the restart was marked applied, not done");
    assert_eq!(fx.runner().spawned_argv().len(), 2);
    fx.runner().reconcile_now();
    assert_eq!(fx.runner().pty_id("h1"), Some(second));
    assert_eq!(fx.runner().spawned_argv().len(), 2);
}

#[test]
fn the_reconcile_worker_runs_with_a_runtime_so_a_new_claude_harness_gets_session_id() {
    // #846: the worker is a plain thread. A probe that, like the real one,
    // errors without an ambient runtime must be answered there, and a
    // pre-allocated id with no transcript must not be resumed.
    let fx = Fx::new();
    fx.runner().set_stand_in(shell_cmd());
    let seen: Arc<std::sync::Mutex<Option<bool>>> = Arc::new(std::sync::Mutex::new(None));
    let rec = Arc::clone(&seen);
    fx.runner().set_session_probe(Arc::new(move |_| {
        let has = tokio::runtime::Handle::try_current().is_ok();
        *rec.lock().unwrap() = Some(has);
        if has {
            Ok(false)
        } else {
            Err("no runtime".to_owned())
        }
    }));
    assert!(
        tokio::runtime::Handle::try_current().is_err(),
        "the test thread is on no runtime, like the worker's would be"
    );
    let h = harness(
        "h1",
        "claude",
        Some(vec!["claude".to_owned()]),
        Some(EXISTING),
    );
    fx.create(room("r1", &fx.work, vec![h]));
    fx.runner().pause_worker(false);
    fx.daemon.start_rooms().unwrap();

    assert!(wait_until(|| running(&fx, "h1")), "the worker starts it");
    let argv = fx.runner().spawned_argv();
    assert_eq!(argv.len(), 1, "{argv:?}");
    assert_eq!(
        *seen.lock().unwrap(),
        Some(true),
        "the probe ran on the worker and saw a runtime"
    );
    assert!(argv[0].iter().any(|p| p == "--session-id"), "{argv:?}");
    assert!(!argv[0].iter().any(|p| p == "--resume"), "{argv:?}");
}
