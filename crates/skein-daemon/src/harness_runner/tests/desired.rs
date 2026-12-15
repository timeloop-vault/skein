//! The runner reconciles the records both ways (#759): starts what they want
//! and nothing runs, restarts exactly once on a changed spec, stops what they
//! no longer want. `reconcile_now` runs the start pass on the test's thread;
//! the fixture pauses the worker so nothing else starts a process.

use skein_proto::room_commands::RoomCommand;
use skein_proto::rooms::{DesiredRun, FrontEnd, LaunchMode};

use super::*;

fn exec(fx: &Fx, cmd: RoomCommand) {
    let out = fx.daemon.rooms.execute("test", vec![cmd]).unwrap();
    assert!(out.refused.is_empty(), "{:?}", out.refused);
}

fn restart_harness(fx: &Fx) {
    exec(
        fx,
        RoomCommand::RestartHarness {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
        },
    );
}

fn set_run(fx: &Fx, run: DesiredRun) {
    exec(
        fx,
        RoomCommand::SetHarnessRun {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            run,
        },
    );
}

fn pty(fx: &Fx) -> Option<String> {
    fx.runner().pty_id("h1")
}

#[test]
fn reconcile_starts_a_wanted_harness_with_no_client_attached() {
    let fx = Fx::with_shell("byoh");
    assert!(pty(&fx).is_none());
    fx.runner().reconcile_now();
    let id = pty(&fx).expect("started");
    assert!(fx.daemon.pty.is_alive(&id));
}

#[test]
fn a_second_reconcile_at_the_same_spec_starts_nothing() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    let id = pty(&fx).unwrap();
    fx.runner().reconcile_now();
    assert_eq!(pty(&fx), Some(id));
    assert_eq!(fx.runner().spawned_argv().len(), 1);
}

#[test]
fn a_restart_intent_with_no_client_replaces_the_process_exactly_once() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    let first = pty(&fx).unwrap();
    restart_harness(&fx);
    fx.runner().reconcile_now();
    let second = pty(&fx).unwrap();
    assert_ne!(first, second);
    assert!(fx.daemon.pty.is_alive(&second));
    fx.runner().reconcile_now();
    assert_eq!(pty(&fx), Some(second));
    assert_eq!(fx.runner().spawned_argv().len(), 2);
}

#[test]
fn a_restart_with_several_attached_clients_spawns_exactly_once() {
    let fx = Fx::with_shell("byoh");
    let first = fx.ensure(false, None).unwrap().spawn.id;
    restart_harness(&fx);
    let runner = Arc::clone(fx.runner());
    let outcomes = std::thread::scope(|s| {
        let reconcile = s.spawn(|| runner.reconcile_now());
        let clients: Vec<_> = (0..4)
            .map(|_| {
                let sink = Recording::default();
                let runner = &runner;
                s.spawn(move || {
                    runner
                        .ensure_running(
                            &EnsureRequest {
                                room_id: "r1".to_owned(),
                                harness_id: "h1".to_owned(),
                                rows: 24,
                                cols: 80,
                                env_profile: None,
                                restart: false,
                                expect_cmd: None,
                                expect_launch: None,
                                run_shell: None,
                                initiator: skein_proto::harness_started::StartInitiator::View,
                            },
                            Some(Box::new(sink)),
                        )
                        .unwrap()
                })
            })
            .collect();
        reconcile.join().unwrap();
        clients
            .into_iter()
            .map(|c| c.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        fx.runner().spawned_argv().len(),
        2,
        "one spawn, one respawn"
    );
    let second = pty(&fx).unwrap();
    assert_ne!(first, second);
    for o in &outcomes {
        assert_eq!(o.spawn.id, second);
    }
    assert!(
        outcomes.iter().filter(|o| o.started).count() <= 1,
        "more than one call claims it started the process"
    );
    assert!(fx.ensure(false, None).is_ok_and(|o| !o.started));
}

#[test]
fn an_exited_process_at_an_unchanged_spec_stays_exited_until_a_restart() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![harness("h1", "byoh", Some(exit_3_cmd()), None)],
    ));
    fx.runner().reconcile_now();
    let first = pty(&fx).unwrap();
    assert!(wait_until(|| fx.daemon.pty.exit_code(&first).is_some()));
    fx.runner().reconcile_now();
    assert_eq!(pty(&fx), Some(first.clone()));
    assert_eq!(fx.runner().spawned_argv().len(), 1);
    restart_harness(&fx);
    fx.runner().reconcile_now();
    assert_ne!(pty(&fx).unwrap(), first);
    assert_eq!(fx.runner().spawned_argv().len(), 2);
}

#[test]
fn a_launch_mode_change_in_the_record_restarts_once_into_the_shell() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![claude_stand_in(
            &fx,
            shell_cmd(),
            "7f3c0a52-0000-4000-8000-000000000759",
        )],
    ));
    fx.runner().reconcile_now();
    let first = pty(&fx).unwrap();
    exec(
        &fx,
        RoomCommand::StartShell {
            room_id: "r1".to_owned(),
            harness_id: "h1".to_owned(),
            argv: shell_cmd(),
        },
    );
    fx.runner().reconcile_now();
    let second = pty(&fx).unwrap();
    assert_ne!(first, second);
    assert_eq!(fx.runner().spawned_argv().last(), Some(&shell_cmd()));
    fx.runner().reconcile_now();
    assert_eq!(pty(&fx), Some(second));
    assert_eq!(fx.runner().spawned_argv().len(), 2);
    let stored = fx.daemon.rooms.rooms()[0].harnesses[0].launch.clone();
    assert_eq!(stored, Some(LaunchMode::Shell { argv: shell_cmd() }));
}

#[test]
fn a_stopped_harness_is_stopped_refused_and_not_started_by_reconcile() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    let id = pty(&fx).unwrap();
    set_run(&fx, DesiredRun::Stopped);
    assert!(pty(&fx).is_none());
    assert!(!fx.daemon.pty.is_alive(&id));
    assert_eq!(
        fx.ensure(false, None).err().map(|e| e.code()),
        Some("stopped")
    );
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_none());
}

/// A harness asked to run again is started by the next reconcile; the spec
/// (restart generation, launch) does not change on `SetHarnessRun`, and the
/// applied spec is dropped for a stopped record, so running again starts it.
#[test]
fn setting_a_stopped_harness_running_again_starts_it() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    set_run(&fx, DesiredRun::Stopped);
    assert!(pty(&fx).is_none());
    set_run(&fx, DesiredRun::Running);
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_some(), "running again after a stop starts it");
}

#[test]
fn archiving_stops_and_unarchiving_starts_again() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    let first = pty(&fx).unwrap();
    exec(
        &fx,
        RoomCommand::ArchiveRoom {
            room_id: "r1".to_owned(),
            closed_by: None,
        },
    );
    assert!(pty(&fx).is_none());
    assert!(!fx.daemon.pty.is_alive(&first));
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_none(), "an archived room stays stopped");
    exec(
        &fx,
        RoomCommand::UnarchiveRoom {
            room_id: "r1".to_owned(),
        },
    );
    fx.runner().reconcile_now();
    let second = pty(&fx).expect("started again");
    assert!(fx.daemon.pty.is_alive(&second));
}

#[test]
fn a_refused_start_is_attempted_once_and_a_client_ensure_still_tries() {
    let fx = Fx::with_shell("byoh");
    std::fs::remove_dir_all(&fx.work).unwrap();
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_none());
    // The folder comes back: a retry at the same spec would start it.
    std::fs::create_dir_all(&fx.work).unwrap();
    fx.runner().reconcile_now();
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_none(), "reconcile retried at the same spec");
    assert!(fx.ensure(false, None).unwrap().started);
    assert!(pty(&fx).is_some());
}

#[test]
fn an_explicit_stop_is_not_undone_by_the_next_reconcile() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    assert!(fx.runner().stop_harness("h1"));
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_none());
    assert_eq!(fx.runner().spawned_argv().len(), 1);
}

#[test]
fn reconcile_never_starts_a_non_pty_harness() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![
            harness("h1", "files", None, None),
            harness("h2", "design", None, None),
        ],
    ));
    fx.runner().reconcile_now();
    assert!(pty(&fx).is_none());
    assert!(fx.runner().pty_id("h2").is_none());
    assert_eq!(fx.runner().spawned_argv().len(), 0);
}

#[test]
fn the_worker_starts_an_added_harness_with_no_explicit_reconcile() {
    let fx = Fx::new();
    fx.create(room("r1", &fx.work, vec![]));
    fx.runner().pause_worker(false);
    exec(
        &fx,
        RoomCommand::AddHarness {
            room_id: "r1".to_owned(),
            harness: harness("h1", "byoh", Some(shell_cmd()), None),
            activate: false,
        },
    );
    assert!(
        wait_until(|| pty(&fx).is_some()),
        "the worker started nothing"
    );
}

#[test]
fn the_worker_restarts_a_harness_on_a_restart_intent() {
    let fx = Fx::with_shell("byoh");
    let first = fx.ensure(false, None).unwrap().spawn.id;
    fx.runner().pause_worker(false);
    restart_harness(&fx);
    assert!(
        wait_until(|| pty(&fx).is_some_and(|id| id != first)),
        "the worker did not restart it"
    );
    assert!(wait_until(|| fx.runner().spawned_argv().len() == 2));
}

#[test]
fn the_worker_starts_nothing_until_boot_preparation_has_armed_it() {
    let fx = Fx::new();
    fx.create(room("r1", &fx.work, vec![]));
    // Unpaused but not armed (`pause_worker(false)` would arm it).
    fx.runner()
        .worker_paused
        .store(false, std::sync::atomic::Ordering::SeqCst);
    exec(
        &fx,
        RoomCommand::AddHarness {
            room_id: "r1".to_owned(),
            harness: harness("h1", "byoh", Some(shell_cmd()), None),
            activate: false,
        },
    );
    std::thread::sleep(Duration::from_millis(500));
    assert!(pty(&fx).is_none(), "the worker started before it was armed");
    fx.runner().request_reconcile();
    assert!(wait_until(|| pty(&fx).is_some()), "armed, it starts it");
}

#[test]
fn the_run_spec_differs_by_front_end_and_none_equals_pty() {
    use super::super::desired::RunSpec;
    let mut h = harness("h1", "claude", None, None);
    let none = RunSpec::of(&h);
    h.front_end = Some(FrontEnd::Pty);
    assert_eq!(RunSpec::of(&h), none, "None and Pty are the same spec");
    h.front_end = Some(FrontEnd::Structured);
    assert_ne!(RunSpec::of(&h), none);
}

#[test]
fn a_daemon_booted_with_no_rooms_still_starts_a_harness_the_worker_alone_starts() {
    // #956: the boot load returned no rooms, so the preparation was never
    // "done"; the worker must be armed all the same, or a room created later
    // gets nothing the worker alone starts (here, the first start of a record
    // no view ensured). Not `pause_worker(false)`: it arms as a side effect.
    let fx = Fx::new();
    fx.runner()
        .worker_paused
        .store(false, std::sync::atomic::Ordering::SeqCst);
    fx.daemon.start_rooms().unwrap();
    assert!(fx.daemon.rooms.rooms().is_empty());

    fx.create(room(
        "r1",
        &fx.work,
        vec![harness("h1", "byoh", Some(shell_cmd()), None)],
    ));
    assert!(
        wait_until(|| pty(&fx).is_some()),
        "the worker was never armed by the empty boot load"
    );
}
