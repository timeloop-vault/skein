//! The room-list cache over two whole daemons (#1113): a link coming up fills
//! it in both directions, and what ends or keeps it.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::future::BoxFuture;
use parking_lot::Mutex;
use skein_proto::peer::PeerRequest;
use skein_proto::{Request, Response};

use super::peer_dial_support::{dispatcher_link, now};
use super::peer_mail_support::Pair;
use super::support_http::eventually;
use crate::agent_api::tests::{room, save};
use crate::daemon::Daemon;
use crate::db::CachedRooms;
use crate::dispatch::{ClientStream, RequestContext};
use crate::transport::DaemonLink;

/// The daemon `of`'s cache of `about`.
fn cached(of: &Daemon, about: &str) -> Option<CachedRooms> {
    of.db.cached_peer_rooms(about).unwrap()
}

fn ids(cache: Option<CachedRooms>) -> Vec<String> {
    cache.map_or_else(Vec::new, |c| c.rooms.into_iter().map(|r| r.id).collect())
}

async fn filled(of: &Daemon, about: &str) {
    eventually("the cache", || ids(cached(of, about)).len() == 2).await;
}

/// Both daemons linked, live and holding each other's list.
async fn both_cached() -> (Pair, String, String) {
    let pair = Pair::linked(None).await;
    let (a, b) = (pair.a.identity.daemon_id.clone(), pair.b.id.clone());
    filled(&pair.a, &b).await;
    filled(&pair.b.daemon, &a).await;
    (pair, a, b)
}

/// Answers `listRooms` with a refusal while one is set.
struct Switch {
    inner: Arc<dyn DaemonLink>,
    refuse: Mutex<Option<&'static str>>,
    asked: AtomicUsize,
}

impl DaemonLink for Switch {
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
        if matches!(request, Request::Peer(PeerRequest::ListRooms {})) {
            self.asked.fetch_add(1, Ordering::SeqCst);
            if let Some(code) = *self.refuse.lock() {
                return Box::pin(async move { Err(code.to_owned()) });
            }
        }
        self.inner.request_with(ctx, request, stream)
    }
}

impl Switch {
    fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }

    /// Has `a` fetch `b` and waits until `b` was asked.
    async fn fetch(&self, pair: &Pair) {
        let before = self.asked();
        pair.a.peer_refresher.wake_live(&pair.b.id);
        eventually("the fetch", || self.asked() > before).await;
    }
}

/// `b` answering `a` through a [`Switch`] that refuses with `code` from the
/// start, so the fetch over the new connection stores nothing.
async fn switched(pair: &mut Pair, code: &'static str) -> Arc<Switch> {
    let switch = Arc::new(Switch {
        inner: dispatcher_link(&pair.b.daemon),
        refuse: Mutex::new(Some(code)),
        asked: AtomicUsize::new(0),
    });
    pair.b.serve_over(switch.clone()).await;
    eventually("the fetch over the new connection", || switch.asked() > 0).await;
    switch
}

#[tokio::test(flavor = "multi_thread")]
async fn a_link_coming_up_fills_the_cache_on_both_ends() {
    let (pair, a, b) = both_cached().await;
    for (of, about) in [(&pair.a, &b), (&pair.b.daemon, &a)] {
        let cache = cached(of, about).unwrap();
        assert!(!cache.has_more);
        assert!(cache.as_of_ms <= now());
        let mut got = ids(Some(cache));
        got.sort();
        assert_eq!(got, ["s1", "s2"]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_fetch_keeps_the_cache_and_listing_disabled_deletes_it() {
    let (mut pair, _, b) = both_cached().await;
    let before = cached(&pair.a, &b);
    let switch = switched(&mut pair, "internal").await;

    // Fetches of one peer do not overlap: this one starts after the last one
    // was dealt with.
    switch.fetch(&pair).await;
    switch.fetch(&pair).await;
    assert_eq!(cached(&pair.a, &b), before);

    *switch.refuse.lock() = Some("listing_disabled");
    switch.fetch(&pair).await;
    eventually("the deletion", || cached(&pair.a, &b).is_none()).await;

    *switch.refuse.lock() = None;
    save(&pair.b.daemon.db, &[room("s3", Vec::new())]);
    switch.fetch(&pair).await;
    eventually("the new list", || {
        ids(cached(&pair.a, &b)).contains(&"s3".into())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_removed_link_or_credential_deletes_the_cache() {
    let (pair, a, b) = both_cached().await;
    pair.b.daemon.devices.revoke_peer(&a, None, now()).unwrap();
    eventually("the acceptor's deletion", || {
        cached(&pair.b.daemon, &a).is_none()
    })
    .await;
    assert!(cached(&pair.a, &b).is_some(), "still dialed");
    pair.a.peer_links.unlink(&b).unwrap();
    eventually("the dialer's deletion", || cached(&pair.a, &b).is_none()).await;
}
