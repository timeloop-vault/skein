//! The HTTP side of the network listener (#978): `GET /ws` and, since #979,
//! `POST /pair` (in `pair`); nothing else. The device token is checked BEFORE
//! the upgrade (D10). The token and the `Authorization` header are never
//! logged and nothing here prints them.
//!
//! Order of checks in `/ws` (#979): method, the per-address failure limiter
//! (429 before any db lookup), the bearer token (every 401 counts as a
//! failure), a registered connection for the device (revoke and expiry close
//! it; a revoke that wins the race counts as a failure, over the per-device
//! cap is 429 and counts as neither), the limiter's success (clears the
//! address's count), then the upgrade. The refusal answers
//! live in `refusal`.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{WebSocketUpgrade, rejection::WebSocketUpgradeRejection};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use parking_lot::Mutex;
use tokio::sync::mpsc;

use super::listener::Slot;
use super::pair::pair_route;
use super::rate_limit::RateLimiter;
use super::refusal::{Cause, rate_limited, refused, too_many};
use super::{MAX_WS_MESSAGE, NetLimits, ws_stream};
use crate::devices::{CloseReason, Devices, RegisterRefusal, TokenCheck};
use crate::dispatch::ConnectionOrigin;
use crate::transport::connection::{Shared, serve_connection};

/// What the handler of one connection needs. No `Debug`: keep it from ever
/// printing anything by accident.
pub(super) struct UpgradeCtx {
    pub(super) shared: Arc<Shared>,
    pub(super) devices: Devices,
    pub(super) limits: Arc<NetLimits>,
    /// One per listener: the failure limiter, asked before any db lookup.
    pub(super) limiter: Arc<RateLimiter>,
    pub(super) peer: SocketAddr,
    /// The unauthenticated slot; taken (freed) once the token is accepted.
    pub(super) slot: Arc<Mutex<Option<Slot>>>,
    /// Set when the request head has been parsed (the header timeout's end).
    pub(super) head_seen: Arc<AtomicBool>,
    pub(super) alive: mpsc::Sender<()>,
}

/// The router of one connection: `/ws` and `/pair`, everything else 404.
pub(super) fn router(ctx: Arc<UpgradeCtx>) -> Router {
    Router::new()
        .route("/ws", any(ws_route))
        .route("/pair", any(pair_route))
        .fallback(not_found)
        .with_state(ctx)
}

async fn not_found(State(ctx): State<Arc<UpgradeCtx>>) -> StatusCode {
    ctx.head_seen.store(true, Ordering::SeqCst);
    StatusCode::NOT_FOUND
}

/// A 401 that also counts against the peer's address.
fn failed(ctx: &UpgradeCtx, cause: Cause) -> Response {
    ctx.limiter.record_failure(ctx.peer.ip(), Instant::now());
    refused(ctx.peer, cause)
}

async fn ws_route(
    State(ctx): State<Arc<UpgradeCtx>>,
    method: Method,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    ctx.head_seen.store(true, Ordering::SeqCst);
    if method != Method::GET {
        return StatusCode::NOT_FOUND.into_response();
    }
    let peer = ctx.peer;
    // Before the token is read and before any db lookup; a blocked request
    // is not itself a failure.
    if let Err(remaining) = ctx.limiter.check(peer.ip(), Instant::now()) {
        return rate_limited(peer, remaining);
    }
    let Some(token) = bearer_token(&headers) else {
        return failed(&ctx, Cause::Missing);
    };
    let devices = ctx.devices.clone();
    let token = token.to_owned();
    // sqlite: off the async threads.
    let checked =
        tokio::task::spawn_blocking(move || devices.authenticate(&token, crate::review::now_ms()))
            .await;
    let (device_id, expires_ms) = match checked {
        Ok(Ok(TokenCheck::Active {
            device_id,
            expires_ms,
        })) => (device_id, expires_ms),
        Ok(Ok(TokenCheck::Unknown)) => return failed(&ctx, Cause::Unknown),
        Ok(Ok(TokenCheck::Revoked)) => return failed(&ctx, Cause::Revoked),
        Ok(Ok(TokenCheck::Expired)) => return failed(&ctx, Cause::Expired),
        Ok(Err(e)) => {
            tracing::error!(%peer, error = %e, "device token check failed");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        Err(e) => {
            tracing::error!(%peer, error = %e, "device token check did not finish");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    // Authenticated: the slot is free from here.
    ctx.slot.lock().take();
    let guard = match ctx.devices.register_connection(
        &device_id,
        expires_ms,
        ctx.limits.max_connections_per_device,
    ) {
        Ok(guard) => guard,
        // A revoke won the race after the lookup: a revoked token.
        Err(RegisterRefusal::Revoked) => return failed(&ctx, Cause::Revoked),
        // Neither a success nor a failure for the limiter: the token was good.
        Err(RegisterRefusal::TooMany) => return too_many(peer, &device_id),
    };
    // Only a registered connection clears the address's count.
    ctx.limiter.record_success(peer.ip());
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        // A good token on a request that is no upgrade: axum's own answer.
        Err(rejection) => return rejection.into_response(),
    };
    tracing::info!(%peer, %device_id, "network connection accepted");
    let shared = Arc::clone(&ctx.shared);
    let limits = Arc::clone(&ctx.limits);
    let alive = ctx.alive.clone();
    upgrade
        .max_message_size(MAX_WS_MESSAGE)
        .max_frame_size(MAX_WS_MESSAGE)
        .on_upgrade(move |ws| async move {
            let (app_end, pump_end) = tokio::io::duplex(limits.chunk());
            let origin = ConnectionOrigin::Remote {
                device_id: device_id.clone(),
            };
            {
                let serve = serve_connection(app_end, shared, origin);
                // The signal of a revoke or an expiry; the pump closes on it.
                let stop = async {
                    let reason = match guard.closed().await {
                        CloseReason::Revoked => "revoked",
                        CloseReason::Expired => "expired",
                    };
                    tracing::info!(%peer, %device_id, reason, "network connection closed by device state");
                    reason
                };
                let pump = ws_stream::pump(ws, pump_end, &limits, stop);
                tokio::pin!(serve, pump);
                tokio::select! {
                    // The pump ended first: the pipe end it dropped is EOF for
                    // `serve_connection`, which runs its cleanup.
                    () = &mut pump => {
                        serve.await;
                    }
                    // The connection ended first (a backlog overrun, say): the
                    // pump may be stuck on a peer that reads nothing, so it gets
                    // the close grace and is then dropped, closing the socket.
                    () = &mut serve => {
                        let _ = tokio::time::timeout(ws_stream::CLOSE_GRACE, &mut pump).await;
                    }
                }
            }
            tracing::info!(%peer, %device_id, "network connection ended");
            // Only now, so `devices.list` counts the connection until its end.
            drop(guard);
            drop(alive);
        })
}

/// The token of `Authorization: Bearer <token>`: scheme compared without
/// case, one space, a non-empty rest.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
