//! The task of one link: connect, hold the connection, answer the peer's
//! calls, and go again as `outcome` says.

use std::sync::Arc;

use skein_client::CallReceiver;
use skein_proto::peer::PeerRequest;
use skein_proto::peers::PeerLinkState;
use skein_proto::wire::{Capability, ClientCall, ClientKind, Hello, RemoteEndpoint};
use skein_proto::{Request, Response};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

use super::links::{Shared, Status};
use super::outcome::{Backoff, Next, after_close, after_connect_error, wrong_identity};
use crate::dispatch::RequestContext;
use crate::transport::DaemonLink;

/// Requests of one peer handled at once.
const MAX_CALLS: usize = 32;

/// Runs until the link is refused or the task stops being current.
pub(super) async fn run(
    shared: Arc<Shared>,
    daemon_id: String,
    generation: u64,
    endpoint: RemoteEndpoint,
) {
    let limit = Arc::new(Semaphore::new(MAX_CALLS));
    let mut backoff = Backoff::default();
    loop {
        if shared.link_if_current(&daemon_id, generation).is_none() {
            return;
        }
        let mut hello = Hello::new(ClientKind::Daemon, vec![Capability::Peer]);
        hello.daemon_id = Some(shared.own_id.clone());
        let mut lived = None;
        let next = match (shared.connect)(endpoint.clone(), hello).await {
            Err(e) => after_connect_error(&e),
            Ok(client) => {
                if let Some(reason) = wrong_identity(&shared.own_id, &daemon_id, client.daemon_id())
                {
                    Next::Refused(reason)
                } else {
                    let calls = client.take_calls();
                    let live = Status::of(PeerLinkState::Live);
                    if !shared.report(&daemon_id, generation, live, Some(client.clone())) {
                        return;
                    }
                    tracing::info!(%daemon_id, "peer link is live");
                    let since = Instant::now();
                    if let Some(calls) = calls {
                        answer_calls(calls, &shared, &daemon_id, generation, &limit).await;
                    }
                    client.closed().await;
                    lived = Some(since.elapsed());
                    after_close(client.close_reason())
                }
            }
        };
        match next {
            Next::Refused(reason) => {
                if shared.report(&daemon_id, generation, Status::refused(reason), None) {
                    tracing::warn!(%daemon_id, reason, "peer link refused");
                }
                return;
            }
            Next::Incompatible => {
                let status = Status::of(PeerLinkState::Incompatible);
                if !shared.report(&daemon_id, generation, status, None) {
                    return;
                }
                tracing::debug!(%daemon_id, "peer link incompatible, retrying");
                tokio::time::sleep(shared.timings.incompatible_retry).await;
            }
            Next::Offline { floor } => {
                let status = Status::of(PeerLinkState::Offline);
                if !shared.report(&daemon_id, generation, status, None) {
                    return;
                }
                let wait = backoff.wait(&shared.timings, lived, floor);
                tracing::debug!(%daemon_id, ?wait, "peer link offline, retrying");
                tokio::time::sleep(wait).await;
            }
        }
    }
}

/// Until the connection ends or the task stops being current. A running
/// handler outlives it; its answer then goes nowhere.
async fn answer_calls(
    mut calls: CallReceiver,
    shared: &Shared,
    daemon_id: &str,
    generation: u64,
    limit: &Arc<Semaphore>,
) {
    while let Some(incoming) = calls.recv().await {
        match admit(&incoming.call, limit) {
            Err(refusal) => incoming.reply(Err(refusal.to_owned())),
            Ok((request, permit)) => {
                let Some(link) = shared.link_if_current(daemon_id, generation) else {
                    return;
                };
                let response = handle(&link, daemon_id, request);
                tokio::spawn(async move {
                    let _permit = permit;
                    incoming.reply(response.await);
                });
            }
        }
    }
}

/// Only peer requests are served here: the other calls never reach this
/// daemon's clients.
fn admit(
    call: &ClientCall,
    limit: &Arc<Semaphore>,
) -> Result<(PeerRequest, OwnedSemaphorePermit), &'static str> {
    match call {
        ClientCall::Peer { request } => Arc::clone(limit)
            .try_acquire_owned()
            .map(|permit| (request.clone(), permit))
            .map_err(|_| "rate_limited"),
        ClientCall::Agent { .. } | ClientCall::Capture { .. } => Err("peer_scope"),
    }
}

fn handle(
    link: &Arc<dyn DaemonLink>,
    daemon_id: &str,
    request: PeerRequest,
) -> impl Future<Output = Response> + Send + 'static {
    let context = RequestContext::peer(None, daemon_id.to_owned(), None);
    link.request_with(context, Request::Peer(request), None)
}

#[cfg(test)]
mod tests {
    use futures_util::future::BoxFuture;
    use parking_lot::Mutex;
    use skein_proto::wire::CaptureRect;

    use super::*;
    use crate::dispatch::ClientStream;
    use crate::dispatch::ConnectionOrigin;

    #[derive(Default)]
    struct Recorder(Mutex<Vec<(RequestContext, String)>>);

    impl DaemonLink for Recorder {
        fn request(&self, _: Request, _: Option<ClientStream>) -> BoxFuture<'static, Response> {
            unreachable!("a peer request must carry its origin")
        }

        fn request_now(&self, _: Request, _: Option<ClientStream>) -> Response {
            unreachable!("a peer request must carry its origin")
        }

        fn request_with(
            &self,
            ctx: RequestContext,
            request: Request,
            _: Option<ClientStream>,
        ) -> BoxFuture<'static, Response> {
            self.0.lock().push((ctx, request.name()));
            Box::pin(std::future::ready(Err("seen".to_owned())))
        }
    }

    fn peer_call() -> ClientCall {
        ClientCall::Peer {
            request: PeerRequest::ListRooms {},
        }
    }

    #[test]
    fn only_peer_calls_are_admitted_and_not_past_the_limit() {
        let limit = Arc::new(Semaphore::new(1));
        let agent = ClientCall::Agent {
            id: "1".into(),
            kind: "files.dirty".into(),
            args: serde_json::Value::Null,
        };
        let capture = ClientCall::Capture {
            rect: CaptureRect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            scale: 1.0,
        };
        for call in [agent, capture] {
            assert_eq!(admit(&call, &limit).err(), Some("peer_scope"));
        }
        let held = admit(&peer_call(), &limit).unwrap();
        assert_eq!(admit(&peer_call(), &limit).err(), Some("rate_limited"));
        drop(held);
        assert!(admit(&peer_call(), &limit).is_ok());
    }

    #[tokio::test]
    async fn a_peer_request_runs_as_the_linked_daemon_without_a_credential() {
        let recorder = Arc::new(Recorder::default());
        let link: Arc<dyn DaemonLink> = recorder.clone();
        let response = handle(&link, "peer-id", PeerRequest::ListRooms {}).await;
        assert_eq!(response.err().as_deref(), Some("seen"));
        let seen = recorder.0.lock();
        assert_eq!(seen[0].1, "peer.listRooms");
        assert_eq!(seen[0].0.client, None);
        assert_eq!(
            seen[0].0.origin,
            ConnectionOrigin::Peer {
                peer_daemon_id: "peer-id".into(),
                credential_id: None
            }
        );
    }
}
