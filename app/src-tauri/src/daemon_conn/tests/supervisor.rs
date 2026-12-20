//! Connecting, starting, reconnecting and the mismatch refusals.

use std::time::Duration;

use serde_json::json;
use skein_client::ConnectError;
use skein_daemon::transport::DaemonLink;
use skein_proto::Reply;

use super::fixture::{APP_BUILD, Rig};
use crate::daemon_conn::DaemonState;
use crate::daemon_conn::state::MismatchKind;
use crate::daemon_conn::supervisor::classify;
use crate::daemon_conn::swap_link::NOT_CONNECTED;
use crate::socket_test_support::read_request;

fn generation(state: &DaemonState) -> Option<u64> {
    match state {
        DaemonState::Connected { generation, .. } => Some(*generation),
        _ => None,
    }
}

fn instance(state: &DaemonState) -> String {
    match state {
        DaemonState::Connected { instance_id, .. } => instance_id.clone(),
        other => panic!("not connected: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn connects_to_a_running_daemon_and_requests_round_trip() {
    let rig = Rig::running(APP_BUILD);
    let state = rig.sup.connect_or_start().await;
    assert_eq!(generation(&state), Some(1), "{state:?}");
    assert_eq!(
        rig.link.request(read_request(), None).await,
        Ok(Reply::Json(json!("pong")))
    );
    assert_eq!(rig.daemon_starts(), 0);
    assert_eq!(rig.tray_starts(), 1);
    let recorded = rig.recorded();
    assert_eq!(recorded.first(), Some(&DaemonState::Connecting));
    assert_eq!(recorded.last(), Some(&state));
}

#[tokio::test(flavor = "multi_thread")]
async fn not_running_starts_the_daemon_once_and_connects_when_it_appears() {
    let rig = Rig::new();
    let state = rig.sup.connect_or_start().await;
    assert_eq!(generation(&state), Some(1), "{state:?}");
    assert_eq!(rig.daemon_starts(), 1);
    assert_eq!(rig.tray_starts(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_daemon_that_never_appears_is_failed_after_the_timeout() {
    let rig = Rig::unstartable(Duration::from_millis(200));
    let state = rig.sup.connect_or_start().await;
    assert!(matches!(state, DaemonState::Failed { .. }), "{state:?}");
    assert_eq!(rig.daemon_starts(), 1);
    assert_eq!(rig.tray_starts(), 0);
    assert_eq!(
        rig.link.request(read_request(), None).await,
        Err(NOT_CONNECTED.to_owned())
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_connection_reconnects_to_a_new_daemon() {
    let rig = Rig::running(APP_BUILD);
    let first = rig.sup.connect_or_start().await;
    assert_eq!(generation(&first), Some(1));

    rig.kill_daemon();
    rig.wait_state("reconnecting", |s| {
        matches!(s, DaemonState::Reconnecting | DaemonState::Failed { .. })
    })
    .await;
    rig.wait_state("generation 2", |s| generation(s) == Some(2))
        .await;

    assert_ne!(instance(&rig.sup.state()), instance(&first));
    assert_eq!(rig.daemon_starts(), 1, "the supervisor asked for a daemon");
    assert!(rig.recorded().contains(&DaemonState::Reconnecting));
    assert_eq!(
        rig.link.request(read_request(), None).await,
        Ok(Reply::Json(json!("pong")))
    );
    assert_eq!(rig.tray_starts(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_build_mismatch_installs_no_link() {
    let rig = Rig::running("some-other-build");
    let state = rig.sup.connect_or_start().await;
    assert_eq!(
        state,
        DaemonState::Mismatch {
            kind: MismatchKind::Build,
            daemon: "some-other-build".to_owned(),
            app: APP_BUILD.to_owned(),
        }
    );
    assert_eq!(rig.sup.state(), state);
    assert_eq!(
        rig.link.request(read_request(), None).await,
        Err(NOT_CONNECTED.to_owned())
    );
    assert_eq!(rig.tray_starts(), 0);
    assert_eq!(rig.daemon_starts(), 0);
}

#[test]
fn a_protocol_mismatch_is_classified_and_other_errors_fail() {
    let mismatch = ConnectError::VersionMismatch {
        client: 4,
        daemon: 5,
        message: "m".to_owned(),
    };
    assert_eq!(
        classify(&mismatch),
        DaemonState::Mismatch {
            kind: MismatchKind::Protocol,
            daemon: "5".to_owned(),
            app: "4".to_owned(),
        }
    );
    assert!(matches!(
        classify(&ConnectError::NotOwner),
        DaemonState::Failed { .. }
    ));
    assert!(matches!(
        classify(&ConnectError::Timeout),
        DaemonState::Failed { .. }
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unavailable_supervisor_reports_failed_and_answers_not_connected() {
    use std::sync::Arc;

    use parking_lot::Mutex;

    use crate::daemon_conn::{Launcher, Seams, Supervisor};
    use crate::socket_test_support::NoEvents;

    struct NeverStarts;
    impl Launcher for NeverStarts {
        fn start_daemon(&self) -> Result<crate::daemon_conn::ChildWatch, String> {
            panic!("an unavailable supervisor starts nothing");
        }
        fn start_tray(&self) -> Result<(), String> {
            panic!("an unavailable supervisor starts nothing");
        }
    }

    struct NeverEnds;
    impl crate::daemon_conn::DaemonProcess for NeverEnds {
        fn end_daemon(&self) -> Result<(), String> {
            panic!("an unavailable supervisor ends nothing");
        }
    }

    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&log);
    let seams = Seams {
        launcher: Arc::new(NeverStarts),
        process: Arc::new(NeverEnds),
        emit: Arc::new(move |s| sink.lock().push(s.state.clone())),
        events: Arc::new(NoEvents),
        serve_calls: Arc::new(|_daemon, _receiver| {}),
    };
    let (sup, link) = Supervisor::unavailable(
        "no skeind entry".to_owned(),
        tokio::runtime::Handle::current(),
        seams,
        Arc::default(),
    );
    let failed = DaemonState::Failed {
        message: "no skeind entry".to_owned(),
    };
    assert_eq!(sup.connect_or_start().await, failed);
    assert_eq!(sup.state(), failed);
    assert_eq!(*log.lock(), vec![failed]);
    assert_eq!(
        link.request(read_request(), None).await,
        Err(NOT_CONNECTED.to_owned())
    );
}

mod start_failure {
    use std::sync::Arc;
    use std::time::Duration;

    use skein_proto::wire::Endpoint;

    use crate::daemon_conn::{
        ChildWatch, Config, DaemonKind, DaemonState, Launcher, Seams, Supervisor, Timings,
    };
    use crate::socket_test_support::NoEvents;

    /// "Starts" a skeind that is already dead (or still alive) and has said
    /// something on stderr.
    struct Dying(ChildWatch);
    impl Launcher for Dying {
        fn start_daemon(&self) -> Result<ChildWatch, String> {
            Ok(self.0.clone())
        }
        fn start_tray(&self) -> Result<(), String> {
            Ok(())
        }
    }

    struct NoEnd;
    impl crate::daemon_conn::DaemonProcess for NoEnd {
        fn end_daemon(&self) -> Result<(), String> {
            Ok(())
        }
    }

    async fn failed_message(watch: ChildWatch) -> String {
        let dir = tempfile::Builder::new()
            .prefix("sk")
            .tempdir()
            .expect("tempdir");
        let endpoint = Endpoint::for_profile("com.test.start-failure", dir.path());
        let seams = Seams {
            launcher: Arc::new(Dying(watch)),
            process: Arc::new(NoEnd),
            emit: Arc::new(|_| {}),
            events: Arc::new(NoEvents),
            serve_calls: Arc::new(|_daemon, _receiver| {}),
        };
        let timings = Timings {
            poll_every: Duration::from_millis(5),
            start_timeout: Duration::from_millis(60),
            backoff: vec![Duration::from_millis(5)],
            remote_backoff: vec![Duration::from_millis(5)],
            stop_timeout: Duration::from_millis(50),
        };
        let config = Config {
            kind: DaemonKind::Local,
            endpoint,
            app_build: "build".to_owned(),
            timings,
        };
        let (sup, _link) = Supervisor::new(
            config,
            tokio::runtime::Handle::current(),
            seams,
            Arc::default(),
        );
        match sup.connect_or_start().await {
            DaemonState::Failed { message } => message,
            other => panic!("expected failed, got {other:?}"),
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_exited_skeind_is_named_with_its_code_and_stderr() {
        let watch = ChildWatch::default();
        watch.push_stderr(
            b"skeind: another Skein daemon is already running (pid 7)
",
        );
        watch.set_exit("exited with code 1".to_owned());
        assert_eq!(
            failed_message(watch).await,
            "skeind did not start: exited with code 1: skeind: another Skein daemon is already running (pid 7)"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_running_skeind_keeps_the_timeout_wording() {
        assert_eq!(
            failed_message(ChildWatch::default()).await,
            "skeind did not start within 0 s (still running)"
        );
    }
}
