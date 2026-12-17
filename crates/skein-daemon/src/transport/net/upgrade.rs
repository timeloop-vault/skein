//! The HTTP side of the network listener (#978): `GET /ws` and nothing else,
//! the device token checked BEFORE the upgrade (D10). The token and the
//! `Authorization` header are never logged and nothing here prints them.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use axum::Router;
use axum::extract::State;
use axum::extract::ws::{WebSocketUpgrade, rejection::WebSocketUpgradeRejection};
use axum::http::header::{AUTHORIZATION, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use parking_lot::Mutex;
use tokio::sync::mpsc;

use super::listener::Slot;
use super::{MAX_WS_MESSAGE, NetLimits, ws_stream};
use crate::devices::{Devices, TokenCheck};
use crate::dispatch::ConnectionOrigin;
use crate::transport::connection::{Shared, serve_connection};

/// What the handler of one connection needs. No `Debug`: keep it from ever
/// printing anything by accident.
pub(super) struct UpgradeCtx {
    pub(super) shared: Arc<Shared>,
    pub(super) devices: Devices,
    pub(super) limits: Arc<NetLimits>,
    pub(super) peer: SocketAddr,
    /// The unauthenticated slot; taken (freed) once the token is accepted.
    pub(super) slot: Arc<Mutex<Option<Slot>>>,
    /// Set when the request head has been parsed (the header timeout's end).
    pub(super) head_seen: Arc<AtomicBool>,
    pub(super) alive: mpsc::Sender<()>,
}

/// The router of one connection: `/ws` only, everything else 404.
pub(super) fn router(ctx: Arc<UpgradeCtx>) -> Router {
    Router::new()
        .route("/ws", any(ws_route))
        .fallback(not_found)
        .with_state(ctx)
}

async fn not_found(State(ctx): State<Arc<UpgradeCtx>>) -> StatusCode {
    ctx.head_seen.store(true, Ordering::SeqCst);
    StatusCode::NOT_FOUND
}

/// Why a request was refused; for the log only, never the response.
#[derive(Clone, Copy)]
enum Cause {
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
    let Some(token) = bearer_token(&headers) else {
        return refused(peer, Cause::Missing);
    };
    let devices = ctx.devices.clone();
    let token = token.to_owned();
    // sqlite: off the async threads.
    let checked =
        tokio::task::spawn_blocking(move || devices.authenticate(&token, crate::review::now_ms()))
            .await;
    let device_id = match checked {
        Ok(Ok(TokenCheck::Active { device_id })) => device_id,
        Ok(Ok(TokenCheck::Unknown)) => return refused(peer, Cause::Unknown),
        Ok(Ok(TokenCheck::Revoked)) => return refused(peer, Cause::Revoked),
        Ok(Ok(TokenCheck::Expired)) => return refused(peer, Cause::Expired),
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
            let serve = serve_connection(app_end, shared, origin);
            let pump = ws_stream::pump(ws, pump_end, &limits);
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
            tracing::info!(%peer, %device_id, "network connection ended");
            drop(alive);
        })
}

/// The one answer to every failed authentication: no body, no cause.
fn refused(peer: SocketAddr, cause: Cause) -> Response {
    tracing::warn!(%peer, cause = cause.word(), "network upgrade refused");
    let mut response = StatusCode::UNAUTHORIZED.into_response();
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

/// The token of `Authorization: Bearer <token>`: scheme compared without
/// case, one space, a non-empty rest.
fn bearer_token(headers: &HeaderMap) -> Option<&str> {
    let value = headers.get(AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = value.split_once(' ')?;
    let token = token.trim();
    (scheme.eq_ignore_ascii_case("bearer") && !token.is_empty()).then_some(token)
}
