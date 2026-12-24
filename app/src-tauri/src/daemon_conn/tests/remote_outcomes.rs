//! A remote supervisor's connect and close outcomes (#987): what is retried,
//! what is refused for good, what removal leaves behind. The connect step is
//! failed by `Inner::fault`; no network is involved.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use skein_client::{CloseReason, ConnectError};

use super::fixture::{DAEMON_ID, Rig};
use crate::daemon_conn::{DaemonSet, DaemonState, RefusedReason, Supervisor};
use crate::socket_test_support::wait_until;

/// Fails the connects `fail` asks for (by 0-based attempt number), lets the
/// others through to the real connect; returns the attempt counter.
fn fault(
    sup: &Supervisor,
    fail: impl Fn(usize) -> Option<ConnectError> + Send + Sync + 'static,
) -> Arc<AtomicUsize> {
    let attempts = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&attempts);
    *sup.0.fault.lock() = Some(Arc::new(move || {
        fail(counter.fetch_add(1, Ordering::SeqCst))
    }));
    attempts
}

fn refused(state: &DaemonState) -> Option<RefusedReason> {
    match state {
        DaemonState::Refused { reason, .. } => Some(*reason),
        _ => None,
    }
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn each_refusing_error_is_one_attempt_and_no_reconnect_loop() {
    let cases: [(fn() -> ConnectError, RefusedReason); 6] = [
        (
            || ConnectError::InvalidEndpoint("the address is empty".into()),
            RefusedReason::BadEndpoint,
        ),
        (|| ConnectError::Unauthorized, RefusedReason::Unauthorized),
        (|| ConnectError::KeyMismatch, RefusedReason::KeyMismatch),
        (|| ConnectError::DeviceLimit, RefusedReason::DeviceLimit),
        (
            || ConnectError::TlsSetup("no cipher suites".into()),
            RefusedReason::TlsSetup,
        ),
        (
            || ConnectError::Closed(CloseReason::Revoked),
            RefusedReason::Revoked,
        ),
    ];
    for (error, reason) in cases {
        let rig = Rig::remote(DAEMON_ID);
        rig.bring_daemon_up();
        let attempts = fault(&rig.sup, move |_| Some(error()));

        let state = rig.sup.connect_remote().await;
        settle().await;

        assert_eq!(refused(&state), Some(reason));
        assert_eq!(refused(&rig.sup.state()), Some(reason));
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "{reason:?}");
        assert!(rig.sup.link().get().is_none());
        assert_eq!(
            rig.recorded().len(),
            2,
            "connecting, then refused: {:?}",
            rig.recorded()
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_protocol_mismatch_is_not_retried_either() {
    let rig = Rig::remote(DAEMON_ID);
    let attempts = fault(&rig.sup, |_| {
        Some(ConnectError::VersionMismatch {
            client: 1,
            daemon: 2,
            message: String::new(),
        })
    });

    let state = rig.sup.connect_remote().await;
    settle().await;

    assert!(matches!(state, DaemonState::Mismatch { .. }), "{state:?}");
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_connect_that_is_offline_keeps_retrying_until_connected() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let attempts = fault(&rig.sup, |n| (n < 3).then_some(ConnectError::Timeout));

    let first = rig.sup.connect_remote().await;
    assert!(matches!(first, DaemonState::Failed { .. }), "{first:?}");
    rig.wait_state("connected after retries", |s| {
        matches!(s, DaemonState::Connected { .. })
    })
    .await;

    assert_eq!(attempts.load(Ordering::SeqCst), 4);
    assert_eq!(rig.daemon_starts(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_tls_handshake_keeps_retrying_until_connected() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let attempts = fault(&rig.sup, |n| {
        (n < 3).then(|| ConnectError::Tls("handshake failed".into()))
    });

    let first = rig.sup.connect_remote().await;
    assert!(matches!(first, DaemonState::Failed { .. }), "{first:?}");
    rig.wait_state("connected after retries", |s| {
        matches!(s, DaemonState::Connected { .. })
    })
    .await;

    assert_eq!(attempts.load(Ordering::SeqCst), 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_first_connect_retries_stop_at_a_refusal() {
    let rig = Rig::remote(DAEMON_ID);
    let attempts = fault(&rig.sup, |n| {
        Some(if n < 2 {
            ConnectError::Timeout
        } else {
            ConnectError::Unauthorized
        })
    });

    rig.sup.connect_remote().await;
    rig.wait_state("refused", |s| matches!(s, DaemonState::Refused { .. }))
        .await;
    settle().await;

    assert_eq!(attempts.load(Ordering::SeqCst), 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rate_limit_floors_the_next_wait() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let times = Arc::new(Mutex::new(Vec::<Instant>::new()));
    let seen = Arc::clone(&times);
    fault(&rig.sup, move |_| {
        let mut times = seen.lock();
        times.push(Instant::now());
        (times.len() == 1).then_some(ConnectError::RateLimited {
            retry_after: Duration::from_millis(400),
        })
    });

    rig.sup.connect_remote().await;
    rig.wait_state("connected", |s| matches!(s, DaemonState::Connected { .. }))
        .await;

    let times = times.lock();
    assert!(
        times[1].duration_since(times[0]) >= Duration::from_millis(400),
        "waited {:?}",
        times[1].duration_since(times[0])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_revoked_close_is_refused_and_not_reconnected() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let DaemonState::Connected { generation, .. } = rig.sup.connect_or_start().await else {
        panic!("expected connected");
    };
    let attempts = fault(&rig.sup, |_| None);

    rig.sup
        .on_closed_with(generation, Some(CloseReason::Revoked))
        .await;
    settle().await;

    assert_eq!(refused(&rig.sup.state()), Some(RefusedReason::Revoked));
    assert!(rig.sup.link().get().is_none());
    assert_eq!(attempts.load(Ordering::SeqCst), 0, "no reconnect attempt");
    assert!(!rig.recorded().contains(&DaemonState::Reconnecting));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_close_is_refused_as_expired() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let DaemonState::Connected { generation, .. } = rig.sup.connect_or_start().await else {
        panic!("expected connected");
    };

    rig.sup
        .on_closed_with(generation, Some(CloseReason::Expired))
        .await;

    assert_eq!(refused(&rig.sup.state()), Some(RefusedReason::Expired));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_replaced_close_is_failed_and_reconnected() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let DaemonState::Connected { generation, .. } = rig.sup.connect_or_start().await else {
        panic!("expected connected");
    };

    rig.sup
        .on_closed_with(generation, Some(CloseReason::Replaced))
        .await;

    assert!(
        rig.recorded()
            .iter()
            .any(|state| matches!(state, DaemonState::Failed { .. }))
    );
    assert!(matches!(rig.sup.state(), DaemonState::Connected { .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_local_daemon_never_reads_a_close_reason_as_a_refusal() {
    let rig = Rig::running(super::fixture::APP_BUILD);
    let DaemonState::Connected { generation, .. } = rig.sup.connect_or_start().await else {
        panic!("expected connected");
    };

    rig.sup
        .on_closed_with(generation, Some(CloseReason::Revoked))
        .await;

    assert!(!matches!(rig.sup.state(), DaemonState::Refused { .. }));
    assert!(rig.recorded().contains(&DaemonState::Reconnecting));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_ordinary_close_reconnects_a_remote() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    rig.sup.connect_or_start().await;

    rig.kill_daemon();
    rig.wait_state("dropped", |s| {
        matches!(s, DaemonState::Reconnecting | DaemonState::Failed { .. })
    })
    .await;
    rig.bring_daemon_up();
    rig.wait_state("reconnected", |s| {
        matches!(s, DaemonState::Connected { generation: 2, .. })
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_user_retry_leaves_refused() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    fault(&rig.sup, |n| (n == 0).then_some(ConnectError::Unauthorized));
    rig.sup.connect_remote().await;
    assert!(refused(&rig.sup.state()).is_some());

    let state = rig.sup.start().await;

    assert!(matches!(state, DaemonState::Connected { .. }), "{state:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_user_retry_leaves_a_protocol_mismatch() {
    let rig = Rig::remote(DAEMON_ID);
    rig.bring_daemon_up();
    let attempts = fault(&rig.sup, |n| {
        (n == 0).then_some(ConnectError::VersionMismatch {
            client: 1,
            daemon: 2,
            message: String::new(),
        })
    });
    rig.sup.connect_remote().await;
    assert!(matches!(rig.sup.state(), DaemonState::Mismatch { .. }));

    let state = rig.sup.start().await;

    assert!(matches!(state, DaemonState::Connected { .. }), "{state:?}");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_local_daemon_classifies_as_before() {
    for error in [
        ConnectError::Unauthorized,
        ConnectError::KeyMismatch,
        ConnectError::Closed(CloseReason::Revoked),
    ] {
        let rig = Rig::unstartable(Duration::from_millis(50));
        let shown = error.to_string();
        let slot = Mutex::new(Some(error));
        fault(&rig.sup, move |_| slot.lock().take());

        let state = rig.sup.connect_or_start().await;

        assert_eq!(state, DaemonState::Failed { message: shown });
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_host_mid_connect_never_adopts_and_emits_nothing_after() {
    let local = Rig::new();
    let rig = Rig::remote("r1");
    rig.bring_daemon_up_named("r1");
    let set = DaemonSet::new(local.sup.clone());
    set.add_remote("r1".to_owned(), rig.sup.clone());
    // The connect step takes a while: the removal lands inside it.
    fault(&rig.sup, |_| {
        std::thread::sleep(Duration::from_millis(300));
        None
    });
    let sup = rig.sup.clone();
    let connecting = tokio::spawn(async move { sup.connect_remote().await });
    tokio::time::sleep(Duration::from_millis(100)).await;

    assert!(set.remove_remote("r1"));
    let seen = rig.recorded().len();
    connecting.await.unwrap();
    settle().await;

    assert!(rig.sup.link().get().is_none(), "never adopted");
    assert_eq!(rig.recorded().len(), seen, "nothing emitted after removal");
    let DaemonState::Stopped { reason } = rig.recorded().last().cloned().unwrap() else {
        panic!("the last state is stopped");
    };
    assert_eq!(reason, "This host was removed.");
    assert_eq!(rig.sup.state(), DaemonState::Stopped { reason });
    assert!(set.resolve(Some("r1")).is_err());
    assert!(!set.remove_remote("r1"), "already gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_connected_host_closes_its_socket_and_ends_the_retry_loop() {
    let local = Rig::new();
    let rig = Rig::remote("r1");
    rig.bring_daemon_up_named("r1");
    let set = DaemonSet::new(local.sup.clone());
    set.add_remote("r1".to_owned(), rig.sup.clone());
    rig.sup.connect_remote().await;
    let client = rig.sup.0.client.lock().clone().expect("connected");
    let closed = client.closed();
    drop(client);

    set.remove_remote("r1");

    tokio::time::timeout(Duration::from_secs(5), closed)
        .await
        .expect("the connection was closed");
    assert!(rig.sup.link().get().is_none());
    let events = rig.recorded().len();
    settle().await;
    assert_eq!(rig.recorded().len(), events, "no events after the close");
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_an_offline_host_ends_its_retries() {
    let local = Rig::new();
    let rig = Rig::remote("r1");
    let set = DaemonSet::new(local.sup.clone());
    set.add_remote("r1".to_owned(), rig.sup.clone());
    let attempts = fault(&rig.sup, |_| Some(ConnectError::Timeout));
    rig.sup.connect_remote().await;
    let seen = Arc::clone(&attempts);
    wait_until("retrying", move || seen.load(Ordering::SeqCst) >= 2).await;

    set.remove_remote("r1");
    let at_removal = attempts.load(Ordering::SeqCst);
    let events = rig.recorded().len();
    settle().await;

    assert!(attempts.load(Ordering::SeqCst) <= at_removal + 1);
    assert_eq!(rig.recorded().len(), events);
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_refused_host_ends_its_supervisor() {
    let local = Rig::new();
    let rig = Rig::remote("r1");
    let set = DaemonSet::new(local.sup.clone());
    set.add_remote("r1".to_owned(), rig.sup.clone());
    fault(&rig.sup, |_| Some(ConnectError::Unauthorized));
    rig.sup.connect_remote().await;
    assert!(refused(&rig.sup.state()).is_some());

    assert!(set.remove_remote("r1"));

    assert!(matches!(rig.sup.state(), DaemonState::Stopped { .. }));
    assert!(set.resolve(Some("r1")).is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn adding_a_remote_of_a_known_id_shuts_the_old_one_down() {
    let local = Rig::new();
    let (old, new) = (Rig::remote("r1"), Rig::remote("r1"));
    let set = DaemonSet::new(local.sup.clone());

    assert!(!set.add_remote("r1".to_owned(), old.sup.clone()));
    assert!(set.add_remote("r1".to_owned(), new.sup.clone()));

    assert!(matches!(old.sup.state(), DaemonState::Stopped { .. }));
    assert!(!matches!(new.sup.state(), DaemonState::Stopped { .. }));
}
