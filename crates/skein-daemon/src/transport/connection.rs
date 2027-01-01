//! One client connection of the socket server (#795, #796): the hello
//! handshake, then the frame loop. Generic over the stream, so the named pipe
//! and the Unix socket share all of it.
//!
//! After the hello a client may send `Request`, `RequestNow`, `StreamClose`,
//! `Subscribe` and, answering a daemon call (#797), `ClientReplyJson` and
//! `ClientReplyBytes`, each on a non-zero channel; anything else closes the
//! connection. Replies take no permit; see `client_calls`. Streams are in `streams`, the event subscription in `events`,
//! the writer and its queue in `outgoing`, the handshake in `hello`.
//!
//! A peer daemon (`ConnectionOrigin::Peer`, #1108) may only send `peer` group
//! requests and replies to client calls: its other requests are refused before
//! a stream is opened, its `Subscribe` is refused, its `StreamClose` ignored.

use std::sync::Arc;
use std::time::Duration;

use skein_proto::wire::{FrameHeader, FrameKind, encode_response};
use skein_proto::{Request, Response};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use super::DaemonLink;
use super::client_calls::{ConnectionSender, handle_reply};
use super::events::{LiveSub, subscribe};
use super::frame_io::read_frame;
use super::hello::{Greeted, handshake};
use super::outgoing::{MAX_STREAM_BACKLOG, Outbox, fit, write_loop};
use super::shutdown::{CloseSignal, await_writer};
use super::streams::{self, Entry, Table};
use crate::client_router::{ClientRouter, Closing};
use crate::devices::{Devices, PeerConnectionGuard};
use crate::dispatch::{ConnectionOrigin, PEER_SCOPE, RequestContext, check_peer_scope};
use crate::event_seq::SeqEventSink;

/// How long answered-but-unwritten responses get to drain after the client
/// half-closed; then the writer is aborted and the connection is dropped.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(30);

/// Requests one connection may have in flight (read, not yet written to the
/// client).
pub(super) const MAX_IN_FLIGHT: usize = 256;

/// What the daemon says about itself in its hello reply; the instance id is
/// the event sink's own.
#[derive(Debug, Clone)]
pub struct HelloInfo {
    /// The build version string.
    pub build: String,
    /// The persistent daemon id (#976).
    pub daemon_id: String,
    /// The display host name (#976).
    pub host_name: String,
}

/// What every connection of a server shares.
pub(super) struct Shared {
    pub(super) handler: Arc<dyn DaemonLink>,
    pub(super) events: Arc<SeqEventSink>,
    pub(super) info: HelloInfo,
    /// Bytes of stream frames a connection may have queued; tests lower it.
    pub(super) backlog_cap: usize,
    /// Fired when the server shuts down.
    pub(super) close: CloseSignal,
    /// Where connected clients are registered for the daemon's calls (#797).
    pub(super) clients: Option<Arc<ClientRouter>>,
    /// Where a network device's client kind is recorded (#1210); only the
    /// network listener has devices.
    pub(super) devices: Option<Devices>,
}

impl Shared {
    pub(super) fn new(
        handler: Arc<dyn DaemonLink>,
        events: Arc<SeqEventSink>,
        info: HelloInfo,
    ) -> Self {
        Self {
            handler,
            events,
            info,
            backlog_cap: MAX_STREAM_BACKLOG,
            close: CloseSignal::new(),
            clients: None,
            devices: None,
        }
    }
}

/// Serves one connection until it ends. A protocol error closes this
/// connection only. `origin` is who is on the other end (the local socket
/// passes `Local`); every request of the connection carries it (#978).
pub(super) async fn serve_connection<S>(stream: S, shared: Arc<Shared>, origin: ConnectionOrigin)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    serve_admitted(stream, shared, origin, None).await;
}

/// [`serve_connection`] for a connection the network side registered. A peer's
/// `registration` is activated once its hello is accepted, before the Ok reply
/// (a refused activation drops it unserved), and tells the client router when
/// the connection is closing. Local and device connections have none.
pub(super) async fn serve_admitted<S>(
    stream: S,
    shared: Arc<Shared>,
    origin: ConnectionOrigin,
    registration: Option<&PeerConnectionGuard>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut reader, mut writer) = tokio::io::split(stream);

    let hello = tokio::select! {
        greeted = handshake(&mut reader, &mut writer, &shared, &origin, registration) => greeted,
        () = shared.close.wait() => None,
    };
    let Some(greeted) = hello else {
        return;
    };
    tracing::debug!(client = ?greeted, "socket client connected");

    // Backpressure. At most MAX_IN_FLIGHT requests are between "accepted" and
    // "response written". A frame is read first; only the kinds that produce a
    // response (`Request`, `RequestNow`, `Subscribe`) then await a permit,
    // which travels with the response to the writer and is released after the
    // write (see `outgoing`). So a client at the cap is not read further once
    // one more frame is buffered: that one frame is held in memory while its
    // permit is awaited. A `StreamClose` needs no permit and is processed as
    // soon as it is read. No deadlock: a permit holder awaits only its handler
    // and then a queue push that never waits, a failed writer drops its queue,
    // permits included, and the permit wait ends when the connection dies.
    let permits = Arc::new(Semaphore::new(MAX_IN_FLIGHT));
    let (outbox, rx) = Outbox::new(shared.backlog_cap);
    let outbox = Arc::new(outbox);
    let mut dead = outbox.watch_dead();
    let mut writer_task = tokio::spawn(write_loop(writer, rx, Arc::clone(&outbox)));
    let conn = Conn {
        shared: Arc::clone(&shared),
        outbox: Arc::clone(&outbox),
        table: Arc::new(Table::default()),
        origin,
    };
    let mut live: Option<LiveSub> = None;
    // Dropped with the rest of the teardown: pending calls then fail at once.
    let peer_handle = shared.clients.as_ref().map(|router| {
        let sender = Arc::new(ConnectionSender::new(Arc::clone(&outbox)));
        match greeted {
            Greeted::Client { kind, capabilities } => {
                let local = conn.origin == ConnectionOrigin::Local;
                router.add_peer(kind, local, capabilities, sender)
            }
            Greeted::Daemon { daemon_id } => {
                let closing: Closing = match registration {
                    Some(r) => Arc::new(r.closing_check()),
                    None => Arc::new(|| false),
                };
                router.add_daemon_peer(daemon_id, sender, closing)
            }
        }
    });

    loop {
        let next = tokio::select! {
            biased;
            _ = dead.wait_for(|d| *d) => break,
            () = shared.close.wait() => break,
            next = next_frame(&mut reader) => next,
        };
        let Some((header, payload)) = next else {
            break;
        };
        if header.channel == 0 {
            tracing::warn!(kind = ?header.kind, "frame on channel 0 after hello, closing");
            break;
        }
        let channel = header.channel;
        match header.kind {
            // A peer has nothing open to close; no line per frame.
            FrameKind::StreamClose if conn.is_peer() => continue,
            FrameKind::StreamClose => {
                conn.stream_close(channel, &mut live);
                continue;
            }
            FrameKind::ClientReplyJson | FrameKind::ClientReplyBytes => {
                handle_reply(peer_handle.as_ref(), header.kind, channel, &payload);
                continue;
            }
            FrameKind::Request | FrameKind::RequestNow | FrameKind::Subscribe => {}
            other => {
                tracing::warn!(kind = ?other, channel, "unexpected frame after hello, closing");
                break;
            }
        }
        let permit = tokio::select! {
            biased;
            _ = dead.wait_for(|d| *d) => break,
            () = shared.close.wait() => break,
            permit = Arc::clone(&permits).acquire_owned() => match permit {
                Ok(p) => p,
                Err(_) => break,
            },
        };
        match header.kind {
            // Ordering guarantee: requests are handed to the handler in
            // arrival order (the call happens here, in the read loop), and a
            // `RequestNow` is completed here too. Completion order of plain
            // requests is not guaranteed; responses are matched by channel.
            FrameKind::Request => conn.request(channel, &payload, permit, false),
            FrameKind::RequestNow => conn.request(channel, &payload, permit, true),
            FrameKind::Subscribe if conn.is_peer() => conn.refuse_subscribe(channel, permit),
            FrameKind::Subscribe => subscribe(
                &shared.events,
                &outbox,
                &conn.table,
                &mut live,
                channel,
                &payload,
                permit,
            ),
            _ => unreachable!("only permit-taking kinds get here"),
        }
    }

    // Disconnect: every sink and the subscriber go dead, the table is dropped.
    drop(peer_handle);
    let hard = outbox.is_dead();
    outbox.kill();
    if let Some(sub) = live.take() {
        sub.close(&shared.events);
    }
    conn.table.clear();
    shared.handler.client_closed(conn.table.client_id());
    if hard {
        // The client is gone or too slow to be written to: do not wait.
        writer_task.abort();
    } else {
        // A clean end (the client closed its side): let what was answered
        // reach it. Every permit back means every response is written. The
        // wait ends early when the writer fails, and after DRAIN_TIMEOUT
        // (a handler that never answers must not hold this task forever);
        // then the writer is aborted.
        let all = u32::try_from(MAX_IN_FLIGHT).unwrap_or(u32::MAX);
        tokio::select! {
            drained = permits.acquire_many(all) => {
                if drained.is_ok() {
                    outbox.finish();
                    await_writer(&mut writer_task, &shared.close).await;
                } else {
                    writer_task.abort();
                }
            }
            _ = &mut writer_task => {}
            () = shared.close.limit(DRAIN_TIMEOUT) => {
                tracing::debug!("socket client left responses unwritten, giving up on them");
                writer_task.abort();
            }
        }
    }
    tracing::debug!("socket client disconnected");
}

/// Reads one frame; `None` ends the connection.
async fn next_frame<R: AsyncRead + Unpin>(reader: &mut R) -> Option<(FrameHeader, Vec<u8>)> {
    match read_frame(reader).await {
        Ok(Some(frame)) => Some(frame),
        Ok(None) => None,
        Err(e) => {
            tracing::warn!(error = %e, "socket client protocol error, closing");
            None
        }
    }
}

/// What the frame handlers of one connection work with.
struct Conn {
    shared: Arc<Shared>,
    outbox: Arc<Outbox>,
    table: Arc<Table>,
    /// Who is on the other end; no default.
    origin: ConnectionOrigin,
}

impl Conn {
    /// The context every request of this connection runs under.
    fn context(&self) -> RequestContext {
        RequestContext {
            client: Some(self.table.client_id()),
            origin: self.origin.clone(),
        }
    }

    fn is_peer(&self) -> bool {
        matches!(self.origin, ConnectionOrigin::Peer { .. })
    }

    /// A peer gets no events: the refusal, then the channel's one end.
    fn refuse_subscribe(&self, channel: u32, permit: OwnedSemaphorePermit) {
        if let ConnectionOrigin::Peer {
            peer_daemon_id,
            credential_id,
        } = &self.origin
        {
            tracing::info!(
                peer = %peer_daemon_id,
                credential = credential_id.as_deref().map(tracing::field::display),
                code = PEER_SCOPE,
                "peer subscribe refused"
            );
        }
        self.respond(channel, &Err(PEER_SCOPE.to_owned()), permit);
        let _ = self
            .outbox
            .send_stream(FrameKind::StreamEnd, channel, Vec::new());
    }

    /// Decodes one request and hands it to the handler NOW; its response is
    /// queued when it completes (at once for `now`).
    fn request(&self, channel: u32, payload: &[u8], permit: OwnedSemaphorePermit, now: bool) {
        let request: Request = match serde_json::from_slice(payload) {
            Ok(r) => r,
            Err(e) => {
                self.respond(channel, &Err(format!("malformed request: {e}")), permit);
                return;
            }
        };
        // Before a stream is opened and before the handler. Only for a peer:
        // the dispatcher does the rest, and logs a refusal once either way.
        if self.is_peer()
            && let Err(code) = check_peer_scope(&self.origin, &request)
        {
            self.respond(channel, &Err(code), permit);
            return;
        }
        let stream = match request.stream_kind() {
            None => None,
            Some(kind) => match streams::open(kind, channel, &self.outbox, &self.table) {
                Ok(s) => Some(s),
                Err(e) => {
                    self.respond(channel, &Err(e), permit);
                    return;
                }
            },
        };
        if now {
            let response = self
                .shared
                .handler
                .request_now_with(self.context(), request, stream);
            self.respond(channel, &response, permit);
            return;
        }
        let pending = self
            .shared
            .handler
            .request_with(self.context(), request, stream);
        let outbox = Arc::clone(&self.outbox);
        tokio::spawn(async move {
            let response = pending.await;
            let (kind, body) = fit(encode_response(&response));
            outbox.send_response(kind, channel, body, permit);
        });
    }

    fn respond(&self, channel: u32, response: &Response, permit: OwnedSemaphorePermit) {
        let (kind, body) = fit(encode_response(response));
        self.outbox.send_response(kind, channel, body, permit);
    }

    /// The client stops listening to `channel`; a channel with nothing open
    /// can be a close racing the `StreamEnd`, and is ignored.
    fn stream_close(&self, channel: u32, live: &mut Option<LiveSub>) {
        match self.table.remove(channel) {
            Some(Entry::Stream(state)) => state.close(),
            Some(Entry::Subscription) => {
                if let Some(sub) = live.take_if(|s| s.channel() == channel) {
                    sub.close(&self.shared.events);
                }
            }
            None => tracing::warn!(channel, "StreamClose for a channel with nothing open"),
        }
    }
}
