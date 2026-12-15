//! The clean stop (#798): what is live, the one-way shutting-down flag,
//! stopping everything without touching a record, and `Daemon::shutdown`.

use skein_proto::lifecycle::RunningHarness;
use skein_proto::room_commands::RoomCommand;

use super::{Fx, claude_stand_in, exit_3_cmd, harness, pid_exists, room, shell_cmd, wait_until};
use crate::harness_kind::HarnessKind;
use crate::harness_runner::shutdown::LiveHarness;
use crate::lifecycle::running_harnesses;
use crate::room_store::RoomStore;

fn live_ids(fx: &Fx) -> Vec<String> {
    let mut ids: Vec<String> = fx
        .runner()
        .live_harnesses()
        .into_iter()
        .map(|h| h.harness_id)
        .collect();
    ids.sort();
    ids
}

/// Room `r1` with two stand-in shells, started by the reconcile.
fn two_running() -> (Fx, Vec<u32>) {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![
            harness("h1", "byoh", Some(shell_cmd()), None),
            harness("h2", "byoh", Some(shell_cmd()), None),
        ],
    ));
    fx.runner().reconcile_now();
    let pids = ["h1", "h2"]
        .iter()
        .map(|id| {
            let pty = fx.runner().pty_id(id).expect("started");
            fx.daemon.pty.pid(&pty).expect("pid")
        })
        .collect();
    (fx, pids)
}

#[test]
fn live_harnesses_lists_a_running_one_and_omits_an_exited_one() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![
            harness("h1", "byoh", Some(shell_cmd()), None),
            harness("h2", "byoh", Some(exit_3_cmd()), None),
        ],
    ));
    fx.runner().reconcile_now();
    let gone = fx.runner().pty_id("h2").expect("h2 was started");
    assert!(
        wait_until(|| fx.daemon.pty.exit_code(&gone).is_some()),
        "h2 exits by itself"
    );
    assert_eq!(
        fx.runner().live_harnesses(),
        vec![LiveHarness {
            harness_id: "h1".to_owned(),
            room_id: "r1".to_owned(),
            kind: HarnessKind::Byoh,
        }]
    );
}

#[test]
fn after_begin_shutdown_an_ensure_is_refused() {
    let fx = Fx::with_shell("byoh");
    assert!(!fx.runner().is_shutting_down());
    fx.runner().begin_shutdown();
    assert!(fx.runner().is_shutting_down());
    assert_eq!(
        fx.ensure(false, None).err().map(|e| e.code()),
        Some("shutting_down")
    );
    assert!(fx.runner().pty_id("h1").is_none());
}

#[test]
fn after_begin_shutdown_a_reconcile_starts_nothing() {
    let fx = Fx::with_shell("byoh");
    fx.runner().begin_shutdown();
    fx.runner().reconcile_now();
    assert!(fx.runner().pty_id("h1").is_none());
    assert_eq!(fx.runner().live_harnesses(), Vec::new());
    assert_eq!(fx.runner().spawned_argv(), Vec::<Vec<String>>::new());
}

#[test]
fn stop_all_ends_every_harness_and_changes_no_record() {
    let fx = Fx::new();
    // A Claude one with a stored session, and a plain shell: both wanted.
    let claude = claude_stand_in(&fx, shell_cmd(), "7f3c0a52-0000-4000-8000-000000000798");
    fx.create(room(
        "r1",
        &fx.work,
        vec![claude, harness("h2", "byoh", Some(shell_cmd()), None)],
    ));
    fx.runner().reconcile_now();
    assert_eq!(live_ids(&fx), vec!["h1", "h2"]);
    let pids: Vec<u32> = ["h1", "h2"]
        .iter()
        .map(|id| {
            let pty = fx.runner().pty_id(id).unwrap();
            fx.daemon.pty.pid(&pty).unwrap()
        })
        .collect();

    let before = serde_json::to_string(&fx.daemon.rooms.rooms()).unwrap();
    let revision = fx.daemon.rooms.rooms()[0].revision;
    fx.runner().begin_shutdown();

    assert_eq!(fx.runner().stop_all(), 2);

    assert_eq!(fx.runner().live_harnesses(), Vec::new());
    for pid in pids {
        assert!(wait_until(|| !pid_exists(pid)), "process {pid} survived");
    }
    assert_eq!(
        serde_json::to_string(&fx.daemon.rooms.rooms()).unwrap(),
        before,
        "desiredRun, launch and sessionId are as they were"
    );
    assert_eq!(fx.daemon.rooms.rooms()[0].revision, revision);
    // Nothing is left to stop, so a second call counts none.
    assert_eq!(fx.runner().stop_all(), 0);
}

#[test]
fn a_spawn_in_flight_when_the_shutdown_begins_is_waited_for_and_leaves_nothing() {
    use std::sync::{Arc, Mutex, mpsc};
    use std::time::Duration;

    use crate::harness_runner::EnsureRequest;

    let fx = Fx::with_shell("byoh");
    let (in_spawn, entered) = mpsc::channel::<()>();
    let (go, released) = mpsc::channel::<()>();
    let released = Mutex::new(released);
    fx.runner().pause_points.lock().insert(
        "before_spawn",
        Arc::new(move || {
            in_spawn.send(()).unwrap();
            released.lock().unwrap().recv().unwrap();
        }),
    );
    let runner = Arc::clone(fx.runner());
    std::thread::scope(|s| {
        let ensure = s.spawn(|| {
            runner.ensure_running(
                &EnsureRequest {
                    room_id: "r1".to_owned(),
                    harness_id: "h1".to_owned(),
                    rows: 24,
                    cols: 80,
                    env_profile: None,
                    restart: false,
                    expect_cmd: None,
                    expect_launch: None,
                    initiator: skein_proto::harness_started::StartInitiator::View,
                },
                None,
            )
        });
        // Past the shutdown check, before the spawn: no entry exists yet.
        entered.recv().unwrap();
        runner.begin_shutdown();
        let stop = s.spawn(|| runner.stop_all());
        std::thread::sleep(Duration::from_millis(200));
        assert!(!stop.is_finished(), "stop_all must wait for the spawn");
        go.send(()).unwrap();
        assert_eq!(
            ensure.join().unwrap().err().map(|e| e.code()),
            Some("shutting_down")
        );
        stop.join().unwrap();
    });
    assert_eq!(fx.runner().live_harnesses(), Vec::new());
    assert!(fx.runner().pty_id("h1").is_none());
}

#[test]
fn stop_all_counts_only_the_live_ones() {
    let fx = Fx::new();
    fx.create(room(
        "r1",
        &fx.work,
        vec![
            harness("h1", "byoh", Some(shell_cmd()), None),
            harness("h2", "byoh", Some(exit_3_cmd()), None),
        ],
    ));
    fx.runner().reconcile_now();
    let gone = fx.runner().pty_id("h2").unwrap();
    assert!(wait_until(|| fx.daemon.pty.exit_code(&gone).is_some()));
    assert_eq!(fx.runner().stop_all(), 1);
}

#[test]
fn running_harnesses_follow_the_store_order_and_keep_an_unknown_one_last() {
    let fx = Fx::new();
    // Record order is h2 before h1, and r1 before r2: not id order.
    fx.create(room(
        "r1",
        &fx.work,
        vec![
            harness("h2", "byoh", Some(shell_cmd()), None),
            harness("h1", "byoh", Some(shell_cmd()), None),
        ],
    ));
    fx.create(room(
        "r2",
        &fx.work,
        vec![harness("h3", "byoh", Some(shell_cmd()), None)],
    ));
    fx.runner().reconcile_now();

    let listed = running_harnesses(&fx.daemon.rooms, fx.runner());
    let ids: Vec<&str> = listed.iter().map(|h| h.harness_id.as_str()).collect();
    assert_eq!(ids, ["h2", "h1", "h3"]);
    assert_eq!(
        listed[2],
        RunningHarness {
            harness_id: "h3".to_owned(),
            room_id: "r2".to_owned(),
            room_name: "r2".to_owned(),
            harness_name: "h3".to_owned(),
            kind: HarnessKind::Byoh,
        }
    );

    // A store that has never heard of them: names empty, ordered by id.
    let other = RoomStore::new(fx.daemon.db.clone(), fx.events.clone());
    let orphans = running_harnesses(&other, fx.runner());
    let ids: Vec<&str> = orphans.iter().map(|h| h.harness_id.as_str()).collect();
    assert_eq!(ids, ["h1", "h2", "h3"]);
    assert!(
        orphans
            .iter()
            .all(|h| h.room_name.is_empty() && h.harness_name.is_empty())
    );
    assert_eq!(orphans[0].room_id, "r1");
}

#[test]
fn daemon_status_reports_this_process_and_what_runs() {
    let (fx, _pids) = two_running();
    let status = fx.daemon.status();
    assert_eq!(status.pid, std::process::id());
    assert_eq!(status.running.len(), 2);
}

#[test]
fn shutdown_flushes_a_pending_change_stops_the_harness_and_is_idempotent() {
    let fx = Fx::with_shell("byoh");
    fx.runner().reconcile_now();
    let pid = fx
        .daemon
        .pty
        .pid(&fx.runner().pty_id("h1").expect("started"))
        .expect("pid");

    // A badge is not structural: the store holds it back for the debounce.
    let r = fx.daemon.rooms.rooms().remove(0);
    let mut fields = serde_json::Map::new();
    fields.insert("badge".to_owned(), 7.into());
    fx.daemon.rooms.execute_ok(
        "test",
        vec![RoomCommand::PatchRoom {
            room_id: "r1".to_owned(),
            expected_revision: r.revision,
            fields,
        }],
    );
    let stored = |fx: &Fx| fx.daemon.db.load_all().unwrap().rooms[0].badge;
    assert_ne!(stored(&fx), 7, "the change is still only in memory");

    let report = fx.daemon.shutdown();

    assert_eq!(report.stopped, 1);
    assert_eq!(report.flush_error, None);
    assert_eq!(stored(&fx), 7, "the pending change reached the db");
    assert!(wait_until(|| !pid_exists(pid)), "the process survived");
    assert!(fx.daemon.lifecycle.is_stopping());
    assert!(fx.runner().is_shutting_down());

    let again = fx.daemon.shutdown();
    assert_eq!(again.stopped, 0);
    assert_eq!(again.flush_error, None);
}
