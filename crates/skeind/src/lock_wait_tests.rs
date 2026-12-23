use std::cell::Cell;
use std::future::{Ready, ready};
use std::io;
use std::path::PathBuf;

use super::*;

const EVERY: Duration = Duration::from_millis(1);
/// Longer than any test below needs, for the cases that end by themselves.
const LONG: Duration = Duration::from_secs(10);

fn held() -> InstanceLockError {
    InstanceLockError::Held {
        data_dir: PathBuf::from("data"),
        pid: Some(4242),
    }
}

/// An attempt that finds the lock held `times` times and then gets it.
fn held_for(
    times: u32,
    attempts: &Cell<u32>,
) -> impl FnMut() -> Result<&'static str, InstanceLockError> + '_ {
    move || {
        attempts.set(attempts.get() + 1);
        if attempts.get() > times {
            Ok("lock")
        } else {
            Err(held())
        }
    }
}

/// A probe that finds nobody serving `times` times and then a daemon.
fn unserved_for(times: u32, probes: &Cell<u32>) -> impl FnMut() -> Ready<bool> + '_ {
    move || {
        probes.set(probes.get() + 1);
        ready(probes.get() <= times)
    }
}

#[tokio::test]
async fn a_free_lock_is_taken_at_once() {
    let (attempts, probes) = (Cell::new(0), Cell::new(0));
    let (lock, waited) = wait_for_release(
        held_for(0, &attempts),
        unserved_for(u32::MAX, &probes),
        EVERY,
        LONG,
    )
    .await
    .unwrap();
    assert_eq!(lock, "lock");
    assert_eq!(waited, None);
    assert_eq!((attempts.get(), probes.get()), (1, 0));
}

#[tokio::test]
async fn a_released_lock_is_taken_and_the_wait_reported() {
    let (attempts, probes) = (Cell::new(0), Cell::new(0));
    let (lock, waited) = wait_for_release(
        held_for(3, &attempts),
        unserved_for(u32::MAX, &probes),
        EVERY,
        LONG,
    )
    .await
    .unwrap();
    assert_eq!(lock, "lock");
    assert!(waited.expect("it waited") >= EVERY * 3, "{waited:?}");
    assert_eq!((attempts.get(), probes.get()), (4, 3));
}

#[tokio::test]
async fn a_lock_held_for_good_times_out_at_the_bound() {
    let bound = Duration::from_millis(40);
    let (attempts, probes) = (Cell::new(0), Cell::new(0));
    let started = tokio::time::Instant::now();
    let error = wait_for_release(
        held_for(u32::MAX, &attempts),
        unserved_for(u32::MAX, &probes),
        EVERY,
        bound,
    )
    .await
    .unwrap_err();
    assert!(started.elapsed() >= bound, "{:?}", started.elapsed());
    assert!(
        matches!(&error, LockWaitError::TimedOut { bound: b, .. } if *b == bound),
        "{error:?}"
    );
    let text = error.to_string();
    assert!(text.contains("already running"), "{text}");
    assert!(text.contains("(pid 4242)"), "{text}");
    assert!(text.contains("did not let go within"), "{text}");
    assert!(attempts.get() > 1, "{}", attempts.get());
}

#[test]
fn a_timeout_names_the_bound_in_seconds() {
    let error = LockWaitError::TimedOut {
        held: held(),
        bound: WAIT_BOUND,
    };
    let text = error.to_string();
    assert!(text.ends_with("it did not let go within 20 s"), "{text}");
}

#[tokio::test]
async fn a_live_daemon_refuses_after_one_probe() {
    let (attempts, probes) = (Cell::new(0), Cell::new(0));
    let error = wait_for_release(
        held_for(u32::MAX, &attempts),
        unserved_for(0, &probes),
        EVERY,
        LONG,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, LockWaitError::Lock(InstanceLockError::Held { .. })),
        "{error:?}"
    );
    assert_eq!((attempts.get(), probes.get()), (1, 1));
}

#[tokio::test]
async fn a_daemon_that_starts_serving_ends_the_wait() {
    let (attempts, probes) = (Cell::new(0), Cell::new(0));
    let error = wait_for_release(
        held_for(u32::MAX, &attempts),
        unserved_for(2, &probes),
        EVERY,
        LONG,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, LockWaitError::Lock(InstanceLockError::Held { .. })),
        "{error:?}"
    );
    assert_eq!((attempts.get(), probes.get()), (3, 3));
}

#[tokio::test]
async fn an_io_error_is_not_retried() {
    let (attempts, probes) = (Cell::new(0), Cell::new(0));
    let error = wait_for_release(
        || -> Result<(), InstanceLockError> {
            attempts.set(attempts.get() + 1);
            Err(InstanceLockError::Io {
                path: PathBuf::from("skeind.lock"),
                source: io::Error::other("disk"),
            })
        },
        unserved_for(u32::MAX, &probes),
        EVERY,
        LONG,
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, LockWaitError::Lock(InstanceLockError::Io { .. })),
        "{error:?}"
    );
    assert_eq!((attempts.get(), probes.get()), (1, 0));
}

#[test]
fn a_daemon_that_answers_is_not_nobody_serving() {
    assert!(nobody_serving(Some(&ConnectError::NotRunning)));

    assert!(!nobody_serving(None), "a connect is a live daemon");
    for error in [
        ConnectError::NotOwner,
        ConnectError::Timeout,
        ConnectError::Protocol("bad hello".to_owned()),
        ConnectError::VersionMismatch {
            client: 1,
            daemon: 2,
            message: String::new(),
        },
        ConnectError::Io(io::Error::other("something else")),
    ] {
        assert!(!nobody_serving(Some(&error)), "{error:?}");
    }
}

#[test]
fn a_probe_cut_off_by_a_closing_daemon_is_tried_again() {
    for kind in [
        io::ErrorKind::UnexpectedEof,
        io::ErrorKind::ConnectionReset,
        io::ErrorKind::BrokenPipe,
        io::ErrorKind::ConnectionAborted,
    ] {
        let error = ConnectError::Io(io::Error::from(kind));
        assert!(nobody_serving(Some(&error)), "{error:?}");
    }
}

#[test]
fn a_busy_pipe_counts_as_nobody_serving_on_windows_only() {
    let busy = ConnectError::Io(io::Error::from_raw_os_error(ERROR_PIPE_BUSY));
    assert_eq!(nobody_serving(Some(&busy)), cfg!(windows));
}
