//! `POST /pair` (#979): a device trades the one-time pairing code for its
//! device token, on the same port as `/ws`. The code, the token and the request
//! body are never logged or `Debug`-printed here.
//!
//! Order: method (404), the per-address failure limiter (429 before the body is
//! parsed and before `redeem`), the body (JSON, at most 4 KiB, else 400), then
//! `redeem` on the blocking pool inside a detached task (once the body has been
//! read, a dropped connection still spends, records and logs). Every answer after the limiter check
//! carries `Cache-Control: no-store`. `/pair` never frees the unauthenticated slot.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use skein_proto::accept::{DEVICE_PAIRED_EVENT, DevicePaired};
use skein_proto::devices::{PairRequest, PairResponse};

use super::refusal::rate_limited;
use super::upgrade::UpgradeCtx;
use crate::devices::{PairedDevice, RedeemRefusal};
use crate::event_seq::SeqEventSink;
use crate::event_sink::emit;

/// The largest request body; the real one is a code and a short name.
const MAX_BODY: usize = 4096;

/// The one answer to a missing, wrong or expired code.
const REFUSED_BODY: &str = r#"{"error":"pairing_refused"}"#;
const INVALID_NAME_BODY: &str = r#"{"error":"invalid_name"}"#;

pub(super) async fn pair_route(
    State(ctx): State<Arc<UpgradeCtx>>,
    method: Method,
    body: Body,
) -> Response {
    let response = handle(&ctx, method, body).await;
    // Every path out has read what it will read: the request is complete.
    ctx.head_seen.store(true, Ordering::SeqCst);
    response
}

async fn handle(ctx: &UpgradeCtx, method: Method, body: Body) -> Response {
    if method != Method::POST {
        return StatusCode::NOT_FOUND.into_response();
    }
    let peer = ctx.peer;
    // Before the body is parsed and before `redeem`; a blocked request is not
    // itself a failure.
    if let Err(remaining) = ctx.limiter.check(peer.ip(), Instant::now()) {
        return rate_limited(peer, remaining);
    }
    // Only once the body is in does the header watchdog stand down, so a body
    // cannot trickle for longer than the request head may.
    let bytes = to_bytes(body, MAX_BODY).await;
    ctx.head_seen.store(true, Ordering::SeqCst);
    let request = bytes
        .ok()
        .and_then(|b| serde_json::from_slice::<PairRequest>(&b).ok());
    let Some(request) = request else {
        ctx.limiter.record_failure(peer.ip(), Instant::now());
        tracing::warn!(%peer, "pair request unreadable");
        return bare(StatusCode::BAD_REQUEST);
    };
    let devices = ctx.devices.clone();
    let limiter = Arc::clone(&ctx.limiter);
    let shared = Arc::clone(&ctx.shared);
    // Detached on purpose: hyper drops this handler when the peer closes or the
    // header watchdog fires, and a redeem that already spent the pairing must
    // still record with the limiter and be logged. The handler only awaits the
    // task to build the answer; sqlite runs on the blocking pool inside it.
    let task = tokio::spawn(async move {
        let redeemed = tokio::task::spawn_blocking(move || {
            devices.redeem(
                &request.code,
                request.device_name.as_deref(),
                crate::review::now_ms(),
            )
        })
        .await;
        match redeemed {
            Ok(Ok(paired)) => {
                limiter.record_success(peer.ip());
                tracing::info!(%peer, device_id = %paired.device_id, "device paired");
                announce_paired(&shared.events, &paired);
                Outcome::Paired(paired)
            }
            Ok(Err(
                cause @ (RedeemRefusal::NoOpenPairing
                | RedeemRefusal::WrongCode
                | RedeemRefusal::Expired),
            )) => {
                limiter.record_failure(peer.ip(), Instant::now());
                // The real cause is for the log only: the answer is identical.
                tracing::warn!(%peer, cause = cause.as_code(), "pairing refused");
                Outcome::Refused
            }
            // Only reached with the correct code, and the pairing is not spent,
            // so this may be told apart: it leaks nothing a peer without the
            // code could use, and the client can retry with a better name. Not a
            // limiter failure for the same reason.
            Ok(Err(RedeemRefusal::InvalidName)) => Outcome::InvalidName,
            Ok(Err(RedeemRefusal::Internal(e))) => {
                tracing::error!(%peer, error = %e, "pairing failed");
                Outcome::Failed
            }
            Err(e) => {
                tracing::error!(%peer, error = %e, "pairing did not finish");
                Outcome::Failed
            }
        }
    });
    match task.await {
        Ok(Outcome::Paired(paired)) => {
            let info = &ctx.shared.info;
            let reply = PairResponse {
                device_id: paired.device_id,
                token: paired.token.expose().to_owned(),
                daemon_id: info.daemon_id.clone(),
                host_name: info.host_name.clone(),
            };
            match serde_json::to_vec(&reply) {
                Ok(json) => json_response(StatusCode::OK, json),
                Err(e) => {
                    tracing::error!(%peer, error = %e, "pair reply not encodable");
                    bare(StatusCode::INTERNAL_SERVER_ERROR)
                }
            }
        }
        Ok(Outcome::Refused) => json_response(StatusCode::FORBIDDEN, REFUSED_BODY.into()),
        Ok(Outcome::InvalidName) => {
            json_response(StatusCode::BAD_REQUEST, INVALID_NAME_BODY.into())
        }
        Ok(Outcome::Failed) => bare(StatusCode::INTERNAL_SERVER_ERROR),
        Err(e) => {
            tracing::error!(%peer, error = %e, "pairing task did not finish");
            bare(StatusCode::INTERNAL_SERVER_ERROR)
        }
    }
}

/// Tells the clients, with the id and the stored name only.
fn announce_paired(events: &SeqEventSink, paired: &PairedDevice) {
    let payload = DevicePaired {
        device_id: paired.device_id.clone(),
        name: paired.name.clone(),
    };
    if let Err(e) = emit(events, DEVICE_PAIRED_EVENT, &payload) {
        tracing::warn!(error = %e, "device-paired was not delivered");
    }
}

/// What the detached redeem task found; the handler turns it into an answer.
enum Outcome {
    Paired(PairedDevice),
    Refused,
    InvalidName,
    Failed,
}

/// A body-less answer, still `no-store`: it reports an outcome of a redeem.
fn bare(status: StatusCode) -> Response {
    let mut response = status.into_response();
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn json_response(status: StatusCode, body: Vec<u8>) -> Response {
    let mut response = (status, body).into_response();
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}
