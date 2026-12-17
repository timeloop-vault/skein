//! The network listener (#978, docs/skeind-p3-design.md "Transport"): TLS, then
//! HTTP/1.1, then `GET /ws` upgraded to a WebSocket only for a valid device
//! bearer token (D10), then the ordinary frame protocol over the WebSocket as a
//! byte stream (D9), served by `serve_connection` with
//! `ConnectionOrigin::Remote { device_id }`.
//!
//! - `tls`: the rustls `ServerConfig` of a [`TlsIdentity`](crate::tls_identity::TlsIdentity).
//! - `listener`: bind, the accept loop, the pre-auth limits and shutdown.
//! - `upgrade`: the HTTP side, routing and the token check before the upgrade.
//! - `ws_stream`: the WebSocket as a byte stream, with ping and silence rules.
//!
//! Nothing in here ever logs a token or the `Authorization` header.

use std::time::Duration;

mod listener;
mod tls;
mod upgrade;
mod ws_stream;

pub use listener::{ClaimedNet, NetConfig, NetListener};
pub use tls::server_config;

#[cfg(test)]
mod tests;

/// Bounds of the network listener. `ping_interval` and `silence_timeout` are
/// the design's (20 s, 60 s); the other defaults are starting values the
/// design leaves open.
#[derive(Debug, Clone)]
pub struct NetLimits {
    /// How long a TLS handshake may take (starting value).
    pub tls_handshake_timeout: Duration,
    /// How long the HTTP request head may take to arrive in full, counted
    /// from the end of the handshake, whether the peer sends nothing or
    /// trickles bytes (starting value).
    pub http_header_timeout: Duration,
    /// Connections that have not been authenticated yet, from TCP accept
    /// until their token is accepted. A connection over the cap is closed at
    /// once (starting value).
    pub max_unauthenticated: usize,
    /// A WebSocket ping this often (design).
    pub ping_interval: Duration,
    /// A peer that sent nothing at all, data, ping or pong, for this long is
    /// dropped (design).
    pub silence_timeout: Duration,
    /// The most bytes one outgoing WebSocket message carries, and also the
    /// capacity of the in-memory pipe between the connection and the
    /// WebSocket (starting value, 64 KiB). Used as
    /// `write_chunk.clamp(1, MAX_WS_MESSAGE)`, since a peer running the same limits
    /// refuses a larger message.
    pub write_chunk: usize,
}

impl NetLimits {
    /// `write_chunk` as used: at least 1 byte, at most `MAX_WS_MESSAGE`.
    pub(super) fn chunk(&self) -> usize {
        self.write_chunk.clamp(1, MAX_WS_MESSAGE)
    }
}

impl Default for NetLimits {
    fn default() -> Self {
        Self {
            tls_handshake_timeout: Duration::from_secs(10),
            http_header_timeout: Duration::from_secs(10),
            max_unauthenticated: 64,
            ping_interval: Duration::from_secs(20),
            silence_timeout: Duration::from_secs(60),
            write_chunk: 64 * 1024,
        }
    }
}

/// The largest WebSocket message and frame the server accepts. Well above
/// any `write_chunk` a client sends and far below the 64 MiB `MAX_FRAME_LEN`
/// of the Skein protocol, whose frames may span many messages.
pub(super) const MAX_WS_MESSAGE: usize = 4 * 1024 * 1024;
