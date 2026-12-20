//! The loopback HTTP side of the design preview tunnel (#992): the same
//! route as the daemon's own preview server, answered by pulling the file
//! from a remote daemon in `design.fetch` pages.

use std::future::Future;
use std::sync::Arc;

use axum::Router;
use axum::extract::{Path as UrlPath, RawQuery, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use skein_proto::design_fetch::{DesignFetchMeta, decode_design_fetch};
use skein_proto::request::DesignRequest;

use super::tokens::Tokens;

/// Largest body the forwarder buffers: the daemon's own `MAX_SERVED`. A host
/// claiming more is answered 502, so it cannot make the app buffer without
/// bound.
pub(crate) const MAX_BODY: u64 = 32 * 1024 * 1024;

/// What the forwarder needs from the app's daemons; tests supply a fake.
pub(crate) trait Backend: Send + Sync + 'static {
    /// Whether `daemon_id` is a remote daemon right now. The local daemon
    /// keeps its own direct loopback URL, so it is never served here.
    fn is_remote(&self, daemon_id: &str) -> bool;

    /// Sends a `design` request to `daemon_id` and returns its `Reply::Bytes`.
    fn fetch(
        &self,
        daemon_id: &str,
        request: DesignRequest,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send;
}

struct Shared<B> {
    tokens: Arc<Tokens>,
    backend: B,
    /// The only `Host` value a request may carry: `127.0.0.1:<port>`.
    host: String,
}

/// Serve on `listener` until the process ends.
pub(crate) async fn serve<B: Backend>(
    listener: tokio::net::TcpListener,
    tokens: Arc<Tokens>,
    backend: B,
) {
    let host = match listener.local_addr() {
        Ok(addr) => format!("127.0.0.1:{}", addr.port()),
        Err(e) => {
            tracing::error!(error = %e, "design tunnel: no local address");
            return;
        }
    };
    let state = Arc::new(Shared {
        tokens,
        backend,
        host,
    });
    if let Err(e) = axum::serve(listener, router(state)).await {
        tracing::error!(error = %e, "design tunnel: server stopped");
    }
}

fn router<B: Backend>(state: Arc<Shared<B>>) -> Router {
    Router::new()
        .route(
            "/preview/{token}/{*path}",
            get(serve_file::<B>).options(preflight),
        )
        .fallback(|| async { plain(StatusCode::NOT_FOUND) })
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&state),
            check_host::<B>,
        ))
        .layer(axum::middleware::map_response(standard_headers))
        .with_state(state)
}

/// The DNS-rebinding guard: a name that resolves to 127.0.0.1 but is not
/// `127.0.0.1:<our port>` is refused before anything else looks at it.
async fn check_host<B: Backend>(
    State(state): State<Arc<Shared<B>>>,
    request: Request,
    next: Next,
) -> Response {
    let ok = request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h == state.host);
    if ok {
        next.run(request).await
    } else {
        plain(StatusCode::FORBIDDEN)
    }
}

/// The headers every reply carries, errors and the fallback included.
async fn standard_headers(mut res: Response) -> Response {
    let h = res.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    res
}

async fn preflight() -> Response {
    let mut res = StatusCode::NO_CONTENT.into_response();
    let h = res.headers_mut();
    h.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, HEAD, OPTIONS"),
    );
    h.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("*"),
    );
    res
}

fn plain(status: StatusCode) -> Response {
    let mut res = status.into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    res
}

async fn serve_file<B: Backend>(
    State(state): State<Arc<Shared<B>>>,
    UrlPath((token, path)): UrlPath<(String, String)>,
    RawQuery(query): RawQuery,
) -> Response {
    let Some((daemon_id, room_id)) = state.tokens.lookup(&token) else {
        return plain(StatusCode::NOT_FOUND);
    };
    if !state.backend.is_remote(&daemon_id) {
        return plain(StatusCode::NOT_FOUND);
    }
    match download(
        &state.backend,
        &daemon_id,
        &room_id,
        &path,
        query.as_deref(),
    )
    .await
    {
        Ok(file) => {
            let Some(status) = checked_status(file.status) else {
                return plain(StatusCode::BAD_GATEWAY);
            };
            let mut res = (status, file.body).into_response();
            if let Some(ct) = file
                .content_type
                .and_then(|ct| HeaderValue::from_str(&ct).ok())
            {
                res.headers_mut().insert(header::CONTENT_TYPE, ct);
            }
            res
        }
        Err(e) => {
            // No token in the log: the daemon id and the reason are enough.
            tracing::warn!(daemon = %daemon_id, error = %e, "design tunnel: fetch failed");
            plain(StatusCode::BAD_GATEWAY)
        }
    }
}

/// A status the host reported, if it may be passed on: 200..=599 without 204
/// and 304 (they carry no body). Anything else is the host's lie.
fn checked_status(status: u16) -> Option<StatusCode> {
    if !(200..=599).contains(&status) || matches!(status, 204 | 304) {
        return None;
    }
    StatusCode::from_u16(status).ok()
}

struct Downloaded {
    status: u16,
    content_type: Option<String>,
    body: Vec<u8>,
}

enum Pulled {
    Done(Downloaded),
    /// The file changed between two pages.
    Changed,
}

/// The whole file, pulled page by page. A change between pages restarts
/// from offset 0 once; a second change fails.
async fn download<B: Backend>(
    backend: &B,
    daemon_id: &str,
    room_id: &str,
    path: &str,
    query: Option<&str>,
) -> Result<Downloaded, String> {
    for _ in 0..2 {
        match pull(backend, daemon_id, room_id, path, query).await? {
            Pulled::Done(file) => return Ok(file),
            Pulled::Changed => {}
        }
    }
    Err("the file kept changing while it was fetched".to_owned())
}

async fn page<B: Backend>(
    backend: &B,
    daemon_id: &str,
    request: DesignRequest,
) -> Result<(DesignFetchMeta, Vec<u8>), String> {
    let payload = backend.fetch(daemon_id, request).await?;
    let (meta, body) = decode_design_fetch(&payload)?;
    Ok((meta, body.to_vec()))
}

async fn pull<B: Backend>(
    backend: &B,
    daemon_id: &str,
    room_id: &str,
    path: &str,
    query: Option<&str>,
) -> Result<Pulled, String> {
    let request = |offset: u64| DesignRequest::Fetch {
        room_id: room_id.to_owned(),
        path: path.to_owned(),
        query: query.map(str::to_owned),
        offset,
    };
    let (first, mut body) = page(backend, daemon_id, request(0)).await?;
    if first.offset != 0 {
        return Err("the daemon answered another offset".to_owned());
    }
    if first.total_len > MAX_BODY {
        return Err(format!("the file is too large ({} bytes)", first.total_len));
    }
    loop {
        let received = body.len() as u64;
        if received > first.total_len {
            return Err("the daemon sent more than the file's length".to_owned());
        }
        if received == first.total_len {
            return Ok(Pulled::Done(Downloaded {
                status: first.status,
                content_type: first.content_type,
                body,
            }));
        }
        let (meta, chunk) = page(backend, daemon_id, request(received)).await?;
        if meta.digest != first.digest || meta.total_len != first.total_len {
            return Ok(Pulled::Changed);
        }
        if meta.offset != received {
            return Err("the daemon answered another offset".to_owned());
        }
        if chunk.is_empty() {
            return Err("the daemon sent an empty page before the end".to_owned());
        }
        body.extend_from_slice(&chunk);
    }
}
