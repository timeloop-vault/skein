//! Two whole daemons linked over real TLS (#1111): `a` dials, `b` listens,
//! and either sends mail to the other through its own `MailRouter`. `Tamper`
//! sits in front of a receiver's dispatcher to lose or hold one answer.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use skein_proto::peer::PeerRequest;
use skein_proto::{Request, Response};
use tokio::sync::oneshot;

use super::peer_dial_support::{SideB, dispatcher_link, now};
use super::support_http::eventually;
use crate::agent_api::tests::{harness, room, save};
use crate::daemon::Daemon;
use crate::db::{HarnessMessageRow, MailOutboxRow, OutboxState};
use crate::dispatch::test_support::test_daemon;
use crate::dispatch::{ClientStream, RequestContext};
use crate::peer_mail::{NewSend, SendOutcome};
use crate::transport::DaemonLink;

/// What happens to the first `mailDeliver` a receiver gets.
pub enum Fault {
    /// It is handled, the answer is reported here and never sent.
    LoseReply(oneshot::Sender<Response>),
    /// It is handled only once released; the answer is reported too.
    Hold(oneshot::Receiver<()>, oneshot::Sender<Response>),
    /// It is refused with this code and never handled.
    Refuse(&'static str),
}

struct Tamper {
    inner: Arc<dyn DaemonLink>,
    fault: Mutex<Option<Fault>>,
}

fn tamper(daemon: &Daemon, fault: Fault) -> Arc<dyn DaemonLink> {
    Arc::new(Tamper {
        inner: dispatcher_link(daemon),
        fault: Mutex::new(Some(fault)),
    })
}

impl DaemonLink for Tamper {
    fn request(
        &self,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        self.inner.request(request, stream)
    }

    fn request_now(&self, request: Request, stream: Option<ClientStream>) -> Response {
        self.inner.request_now(request, stream)
    }

    fn request_with(
        &self,
        ctx: RequestContext,
        request: Request,
        stream: Option<ClientStream>,
    ) -> BoxFuture<'static, Response> {
        let mail = matches!(request, Request::Peer(PeerRequest::MailDeliver { .. }));
        let fault = if mail { self.fault.lock().take() } else { None };
        let inner = Arc::clone(&self.inner);
        match fault {
            None => inner.request_with(ctx, request, stream),
            Some(Fault::LoseReply(handled)) => {
                let answer = inner.request_with(ctx, request, stream);
                Box::pin(async move {
                    let _ = handled.send(answer.await);
                    std::future::pending().await
                })
            }
            Some(Fault::Refuse(code)) => Box::pin(async move { Err(code.to_owned()) }),
            Some(Fault::Hold(release, handled)) => {
                // Its own task: the caller giving up must not end it.
                let task = tokio::spawn(async move {
                    let _ = release.await;
                    let answer = inner.request_with(ctx, request, stream).await;
                    let _ = handled.send(answer.clone());
                    answer
                });
                Box::pin(async move { task.await.expect("the held delivery") })
            }
        }
    }
}

/// Which way the mail goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// Over the dialed link.
    AToB,
    /// Over the accepted connection.
    BToA,
}

pub const WAYS: [Way; 2] = [Way::AToB, Way::BToA];

/// Rooms `s1` (`h1`) and `s2` (`h2`).
pub fn rooms(daemon: &Daemon) {
    let claude = |id| harness(id, "claude", "main");
    save(
        &daemon.db,
        &[
            room("s1", vec![claude("h1")]),
            room("s2", vec![claude("h2")]),
        ],
    );
}

pub struct Pair {
    pub a: Daemon,
    a_dir: tempfile::TempDir,
    pub b: SideB,
}

impl Pair {
    /// Linked and live; `fault` is on the receiving end of `way`.
    pub async fn linked(fault: Option<(Way, Fault)>) -> Self {
        let mut b = SideB::start().await;
        let a_dir = tempfile::tempdir().unwrap();
        let a = test_daemon(a_dir.path());
        rooms(&a);
        rooms(&b.daemon);
        let mut a_handler = dispatcher_link(&a);
        match fault {
            None => {}
            Some((Way::AToB, fault)) => {
                let handler = tamper(&b.daemon, fault);
                b.serve_over(handler).await;
            }
            Some((Way::BToA, fault)) => a_handler = tamper(&a, fault),
        }
        let token = b.mint(&a.identity.daemon_id, None);
        a.peer_links
            .link(b.link_at(b.addr.port(), &token), now())
            .unwrap();
        a.peer_links.start(a_handler);
        let pair = Self { a, a_dir, b };
        pair.live().await;
        pair
    }

    async fn live(&self) {
        eventually("the link both ways", || {
            self.a.peer_links.is_live(&self.b.id)
                && self.b.peer_of(&self.a.identity.daemon_id).is_some()
        })
        .await;
    }

    /// No connection in either direction until [`Self::resume`].
    pub async fn pause(&self) {
        self.a
            .peer_links
            .set_enabled(&self.b.id, false, now())
            .unwrap();
        eventually("no link either way", || {
            !self.a.peer_links.is_live(&self.b.id)
                && self.b.peer_of(&self.a.identity.daemon_id).is_none()
        })
        .await;
    }

    pub async fn resume(&self) {
        self.a
            .peer_links
            .set_enabled(&self.b.id, true, now())
            .unwrap();
        self.live().await;
    }

    pub async fn reconnect(&self) {
        self.pause().await;
        self.resume().await;
    }

    fn restart_a(&mut self) {
        self.a.shutdown();
        self.a = test_daemon(self.a_dir.path());
        self.a.peer_links.start(dispatcher_link(&self.a));
    }

    pub fn sender(&self, way: Way) -> &Daemon {
        match way {
            Way::AToB => &self.a,
            Way::BToA => &self.b.daemon,
        }
    }

    pub fn receiver(&self, way: Way) -> &Daemon {
        match way {
            Way::AToB => &self.b.daemon,
            Way::BToA => &self.a,
        }
    }

    /// The daemons come back over their data dirs; a paused link stays so.
    pub async fn restart_sender(&mut self, way: Way) {
        match way {
            Way::AToB => self.restart_a(),
            Way::BToA => self.b.restart().await,
        }
    }

    pub async fn restart_receiver(&mut self, way: Way) {
        match way {
            Way::AToB => self.b.restart().await,
            Way::BToA => self.restart_a(),
        }
    }

    /// Room `s1` of the sender mails room `s1` of the receiver.
    pub fn send(&self, way: Way, body: &str) -> impl Future<Output = SendOutcome> + Send + 'static {
        let router = Arc::clone(&self.sender(way).mail_router);
        let send = NewSend {
            to_daemon_id: self.receiver(way).identity.daemon_id.clone(),
            to_id: "s1".to_owned(),
            from_room_id: "s1".to_owned(),
            from_harness_id: Some("h1".to_owned()),
            from_room_name: Some("sending room".to_owned()),
            from_harness_name: Some("main".to_owned()),
            body: body.to_owned(),
        };
        async move { router.send(send).await.expect("queued") }
    }

    pub fn inbox(&self, way: Way) -> Vec<HarnessMessageRow> {
        self.receiver(way)
            .db
            .all_harness_messages("s1", "h1")
            .unwrap()
    }

    pub fn outbox(&self, way: Way, id: &str) -> MailOutboxRow {
        self.sender(way).db.outbox_message(id).unwrap().unwrap()
    }

    /// Waits for the sender's row to say delivered.
    pub async fn delivered(&self, way: Way, id: &str) -> MailOutboxRow {
        eventually("the delivery", || {
            self.outbox(way, id).state == OutboxState::Delivered
        })
        .await;
        self.outbox(way, id)
    }
}
