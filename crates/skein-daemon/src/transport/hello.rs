//! The handshake of one connection: the hello within [`HELLO_TIMEOUT`] and
//! its answer. What it may claim depends on who is on the other end.

use std::time::Duration;

use skein_proto::PROTO_VERSION;
use skein_proto::wire::{
    Capability, ClientKind, FrameKind, Hello, HelloReply, HostOs, parse_hello, peek_proto_version,
    refused_reply,
};
use tokio::io::{AsyncRead, AsyncWrite};
use uuid::Uuid;

use super::connection::Shared;
use super::frame_io::{read_frame, write_frame};
use crate::devices::PeerConnectionGuard;
use crate::dispatch::{ConnectionOrigin, PEER_SCOPE};

/// How long a new connection has to send its hello.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

/// A peer's hello names our own daemon.
const SELF_LINK: &str = "self_link";
/// A peer's hello names another daemon than its credential does, or none.
const WRONG_DAEMON: &str = "wrong_daemon";

/// Who got through the handshake; #797 routes daemon-to-client calls by it.
#[derive(Debug)]
pub(super) enum Greeted {
    /// A client, as its hello described it.
    Client {
        kind: ClientKind,
        capabilities: Vec<Capability>,
    },
    /// A peer daemon (#1108), as its credential names it.
    Daemon { daemon_id: String },
}

/// Reads the hello within [`HELLO_TIMEOUT`] and answers it; `None` closes.
pub(super) async fn handshake<R, W>(
    reader: &mut R,
    writer: &mut W,
    shared: &Shared,
    origin: &ConnectionOrigin,
    registration: Option<&PeerConnectionGuard>,
) -> Option<Greeted>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    let from_peer = matches!(origin, ConnectionOrigin::Peer { .. });
    let first = tokio::time::timeout(HELLO_TIMEOUT, read_frame(reader)).await;
    let (header, payload) = match first {
        Ok(Ok(Some(frame))) => frame,
        Ok(Ok(None)) => return None,
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "socket hello failed");
            return None;
        }
        Err(_) => {
            tracing::warn!("socket client sent no hello in time, closing");
            return None;
        }
    };
    if header.kind != FrameKind::Hello {
        tracing::warn!(kind = ?header.kind, "first frame was not a hello, closing");
        return None;
    }
    // A parse error can quote the input, so a peer's is not logged.
    let detail = |e: &dyn std::fmt::Display| (!from_peer).then(|| e.to_string());
    let client_version = match peek_proto_version(&payload) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(error = detail(&e), "unreadable hello, closing");
            return None;
        }
    };
    if client_version != PROTO_VERSION {
        tracing::info!(
            client_version,
            "refusing a client with another protocol version"
        );
        send_hello_reply(writer, &refused_reply(client_version)).await;
        return None;
    }
    let hello = match parse_hello(&payload) {
        Ok(h) => h,
        Err(e) => {
            tracing::warn!(error = detail(&e), "malformed hello, closing");
            return None;
        }
    };
    let greeted = match origin {
        // A peer daemon's hello is closed with no reply (#1107) unless the
        // connection authenticated as one. `daemon_id` alone is ignored.
        ConnectionOrigin::Local | ConnectionOrigin::Remote { .. } => {
            if hello.client_kind == ClientKind::Daemon
                || hello.capabilities.contains(&Capability::Peer)
            {
                tracing::warn!("peer daemon hello, closing");
                return None;
            }
            Greeted::Client {
                kind: hello.client_kind,
                capabilities: hello.capabilities,
            }
        }
        ConnectionOrigin::Peer {
            peer_daemon_id,
            credential_id,
        } => {
            if let Some((code, message)) =
                peer_refusal(&hello, &shared.info.daemon_id, peer_daemon_id)
            {
                tracing::info!(
                    peer = %peer_daemon_id,
                    credential = credential_id.as_deref().map(tracing::field::display),
                    code,
                    "peer hello refused"
                );
                let reply = HelloReply::Refused {
                    proto_version: PROTO_VERSION,
                    client_proto_version: client_version,
                    message: message.to_owned(),
                    code: Some(code.to_owned()),
                };
                send_hello_reply(writer, &reply).await;
                return None;
            }
            Greeted::Daemon {
                daemon_id: peer_daemon_id.clone(),
            }
        }
    };
    // Before the Ok reply, so a client that sees it finds it in the list.
    if let (ConnectionOrigin::Remote { device_id }, Greeted::Client { kind, .. }) =
        (origin, &greeted)
    {
        record_kind(shared, device_id, *kind).await;
    }
    // Before the Ok reply, so a client that sees it is live.
    if registration.is_some_and(|r| !r.activate()) {
        tracing::debug!("connection closed before it went live");
        return None;
    }
    let reply = HelloReply::Ok {
        proto_version: PROTO_VERSION,
        build: shared.info.build.clone(),
        instance_id: shared.events.instance_id().to_owned(),
        daemon_id: shared.info.daemon_id.clone(),
        host_name: shared.info.host_name.clone(),
        os: Some(HostOs::current()),
    };
    send_hello_reply(writer, &reply).await.then_some(greeted)
}

/// Notes what a network device says it is (#1210). Display only, so a failure
/// is logged and the connection is served.
async fn record_kind(shared: &Shared, device_id: &str, kind: ClientKind) {
    let Some(devices) = shared.devices.clone() else {
        return;
    };
    let id = device_id.to_owned();
    // sqlite: off the async threads.
    let recorded = tokio::task::spawn_blocking(move || devices.record_kind(&id, kind))
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
    if let Err(e) = recorded {
        tracing::warn!(%device_id, error = %e, "device kind was not recorded");
    }
}

/// Why the hello of a connection authenticated for `credential_daemon` is
/// refused, as `(code, message)`; `None` when it may be served.
fn peer_refusal(
    hello: &Hello,
    own_daemon: &str,
    credential_daemon: &str,
) -> Option<(&'static str, &'static str)> {
    let parse = |id: &str| Uuid::parse_str(id).ok();
    let claimed = hello.daemon_id.as_deref().and_then(parse);
    if claimed.is_some() && claimed == parse(own_daemon) {
        return Some((SELF_LINK, "a daemon cannot link to itself"));
    }
    if claimed.is_none() || claimed != parse(credential_daemon) {
        return Some((WRONG_DAEMON, "the credential belongs to another daemon"));
    }
    let only_peer =
        !hello.capabilities.is_empty() && hello.capabilities.iter().all(|c| *c == Capability::Peer);
    if hello.client_kind != ClientKind::Daemon || !only_peer {
        return Some((PEER_SCOPE, "a peer credential serves a peer daemon only"));
    }
    None
}

async fn send_hello_reply<W: AsyncWrite + Unpin>(writer: &mut W, reply: &HelloReply) -> bool {
    let Ok(body) = serde_json::to_vec(reply) else {
        return false;
    };
    write_frame(writer, FrameKind::HelloReply, 0, &body)
        .await
        .is_ok()
}
