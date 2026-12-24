//! The answers of a refused `/ws` request (#978, #979). None of them carries a
//! body or a cause, and none logs a token or the `Authorization` header.

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::header::{RETRY_AFTER, WWW_AUTHENTICATE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

/// Why a request was refused; for the log only, never the response.
#[derive(Clone, Copy)]
pub(super) enum Cause {
    Missing,
    Unknown,
    Revoked,
    Expired,
}

impl Cause {
    fn word(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Unknown => "unknown",
            Self::Revoked => "revoked",
            Self::Expired => "expired",
        }
    }
}

/// The one answer to every failed authentication: no body, no cause.
pub(super) fn refused(peer: SocketAddr, cause: Cause) -> Response {
    tracing::warn!(%peer, cause = cause.word(), "network upgrade refused");
    let mut response = StatusCode::UNAUTHORIZED.into_response();
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// 429 for an address locked out by the failure limiter. `Retry-After` is the
/// remaining lockout in whole seconds, rounded up, at least 1. Debug level: a
/// flood must not fill the log.
pub(super) fn rate_limited(peer: SocketAddr, remaining: Duration) -> Response {
    tracing::debug!(%peer, "network upgrade rate limited");
    let secs = remaining
        .as_secs()
        .saturating_add(u64::from(remaining.subsec_nanos() > 0))
        .max(1);
    let mut response = StatusCode::TOO_MANY_REQUESTS.into_response();
    response
        .headers_mut()
        .insert(RETRY_AFTER, HeaderValue::from(secs));
    response
}

/// 429 for a device that already has its most live connections: no body, no
/// `Retry-After` (no clock ends it).
pub(super) fn too_many(peer: SocketAddr, device_id: &str) -> Response {
    tracing::warn!(%peer, %device_id, "network upgrade refused, too many connections");
    StatusCode::TOO_MANY_REQUESTS.into_response()
}

/// [`too_many`] for a peer credential with too many connections that have not
/// said their hello.
pub(super) fn too_many_peer(peer: SocketAddr, credential_id: &str) -> Response {
    tracing::warn!(%peer, credential = %credential_id, "network upgrade refused, too many pending connections");
    StatusCode::TOO_MANY_REQUESTS.into_response()
}
