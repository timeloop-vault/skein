//! What a refusal by the listen check does to a listener, to `--listen` and
//! to the status (#1209). A child of `tests.rs`, whose fixture it shares.

use skein_proto::LoggedEvent;
use skein_proto::accept::ACCEPT_CHANGED_EVENT;
use tokio::io::AsyncReadExt;

use super::*;
use crate::event_seq::EventSubscriber;

/// The status as it stood at each `accept-changed`.
pub(super) struct Seen {
    service: Arc<AcceptService>,
    statuses: Mutex<Vec<AcceptStatus>>,
}

impl Seen {
    /// Records from now on.
    pub(super) fn from(f: &Fixture) -> Arc<Self> {
        let seen = Arc::new(Self {
            service: Arc::clone(&f.service),
            statuses: Mutex::new(Vec::new()),
        });
        let events = &f.daemon.event_seq;
        let _ = events.subscribe_live(events.instance_id(), events.current(), seen.clone());
        seen
    }

    pub(super) fn statuses(&self) -> Vec<AcceptStatus> {
        self.statuses.lock().clone()
    }
}

impl EventSubscriber for Seen {
    fn deliver(&self, event: &LoggedEvent) -> bool {
        if event.event == ACCEPT_CHANGED_EVENT {
            let status = self.service.status();
            self.statuses.lock().push(status);
        }
        true
    }
}

/// The status of a setting that is on but refused.
fn assert_refused_while_on(status: &AcceptStatus) {
    assert_eq!(status.state, AcceptState::Off, "{status:?}");
    assert_eq!(status.listening, None);
    assert_eq!(status.error, None);
    assert!(status.enabled);
    assert_eq!(status.unsupported.as_deref(), Some(DATA_DIR_NOT_PRIVATE));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_on_closes_the_open_listener_and_its_connections() {
    let answer = Answer::default();
    let f = Fixture::with_check(answer.check(), None);
    f.start();
    let port = free_port();
    f.service.set(on(port)).await.unwrap();
    let mut held = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    // Let the listener take it up.
    tokio::time::sleep(Duration::from_millis(100)).await;

    answer.refuse();
    let seen = Seen::from(&f);
    assert_eq!(
        f.service.set(on(port)).await.unwrap_err(),
        DATA_DIR_NOT_PRIVATE
    );
    // Nothing is waited for: the listener is closed when `set` returns.
    assert!(!connects(port).await);
    assert_eq!(f.service.listening(), None);
    let status = f.service.status();
    assert_refused_while_on(&status);
    assert_eq!(seen.statuses().last(), Some(&status));
    let mut byte = [0_u8; 1];
    let read = tokio::time::timeout(Duration::from_secs(5), held.read(&mut byte))
        .await
        .expect("the connection stayed open");
    assert!(matches!(read, Ok(0) | Err(_)), "{read:?}");

    answer.allow();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Listening);
    assert_eq!(status.unsupported, None);
    assert!(connects(port).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_on_closes_a_listener_that_was_still_retrying() {
    let holder = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = holder.local_addr().unwrap().port();
    let answer = Answer::default();
    // Too long for the retry loop to ask the check again by itself.
    let f = Fixture::with_retry(answer.check(), None, Duration::from_secs(3600));
    f.start();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Retrying);

    answer.refuse();
    let seen = Seen::from(&f);
    assert_eq!(
        f.service.set(on(port)).await.unwrap_err(),
        DATA_DIR_NOT_PRIVATE
    );
    let status = f.service.status();
    assert_refused_while_on(&status);
    assert_eq!(f.service.listening(), None);
    assert_eq!(seen.statuses().last(), Some(&status));

    drop(holder);
    answer.allow();
    let status = f.service.set(on(port)).await.unwrap();
    assert_eq!(status.state, AcceptState::Listening);
    assert!(connects(port).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_command_refused_before_binding_stays_refused() {
    let f = Fixture::new(None, None);
    let seen = Seen::from(&f);
    let port = free_port();
    f.start_with_listen(StartListen::Refused {
        addr: SocketAddr::from(([127, 0, 0, 1], port)),
        code: DATA_DIR_NOT_PRIVATE,
    });
    let status = f.service.status();
    assert_eq!(status.state, AcceptState::Off);
    assert_eq!(status.error, None);
    assert!(status.set_by_start_command);
    assert_eq!(status.address.as_deref(), Some("127.0.0.1"));
    assert_eq!(status.port, port);
    assert_eq!(status.unsupported.as_deref(), Some(DATA_DIR_NOT_PRIVATE));
    assert_eq!(seen.statuses(), vec![status.clone()]);
    assert!(!connects(port).await);

    let address = AcceptChange {
        address: Some("127.0.0.2".to_owned()),
        ..AcceptChange::default()
    };
    let other_port = AcceptChange {
        port: Some(free_port()),
        ..AcceptChange::default()
    };
    for change in [off(), on(port), address, other_port] {
        assert_eq!(
            f.service.set(change).await.unwrap_err(),
            "set_by_start_command"
        );
    }
    assert_eq!(f.service.status(), status);
}

#[tokio::test(flavor = "multi_thread")]
async fn off_after_a_refused_on_clears_the_refusal() {
    let f = Fixture::new(Some(DATA_DIR_NOT_PRIVATE), None);
    f.start();
    assert_eq!(
        f.service.set(on(free_port())).await.unwrap_err(),
        DATA_DIR_NOT_PRIVATE
    );
    assert_eq!(
        f.service.status().unsupported.as_deref(),
        Some(DATA_DIR_NOT_PRIVATE)
    );

    let seen = Seen::from(&f);
    let status = f.service.set(off()).await.unwrap();
    assert_eq!(status.unsupported, None);
    assert_eq!(seen.statuses().last(), Some(&status));
}
