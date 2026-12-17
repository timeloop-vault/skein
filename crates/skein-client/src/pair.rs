//! Pairing with a remote skeind (#980): one `POST /pair` over the same
//! pinned-key TLS as the WebSocket connect.
//!
//! One call is one attempt and nothing here retries: a failed attempt locks
//! the caller's address out on the server (1 s, doubling to 60 s). The code and
//! the returned token are secrets: no error, Debug output or log line carries
//! either, and no body is ever logged.

use std::fmt;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper::header::{CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HOST, RETRY_AFTER};
use hyper::{Method, Request};
use hyper_util::rt::TokioIo;
use skein_proto::devices::PairRequest;
pub use skein_proto::devices::PairResponse;

use crate::error::ConnectError;
use crate::remote::open_tls;
use crate::tls::{self, KeyPin};

/// TCP, TLS, the request and the answer together must finish within this.
const PAIR_TIMEOUT: Duration = Duration::from_secs(15);

/// The most response body read; a larger one is a protocol fault.
const MAX_RESPONSE_BODY: usize = 16 * 1024;

/// Why [`pair`] failed.
#[derive(Debug)]
pub enum PairError {
    /// The key hash or address is unusable; nothing was sent.
    InvalidEndpoint(String),
    /// The host could not be reached; the request was not sent.
    Io(io::Error),
    /// The host presented a key other than the pinned one. The TLS handshake
    /// fails first, so the code never left this machine.
    KeyMismatch,
    /// The TLS handshake failed for another reason; the request was not sent.
    Tls(String),
    /// `pairing_refused`: no open pairing, a wrong code or an expired one,
    /// which the server does not tell apart. Final for this code: never retry.
    Refused,
    /// `invalid_name`: the code was right and is not spent; retry with a
    /// better device name.
    InvalidName,
    /// Any other 400: the request was malformed, a client bug.
    BadRequest,
    /// The address is locked out; `retry_after` is how long to wait, when the
    /// server said.
    RateLimited { retry_after: Option<Duration> },
    /// The server answered 500, or any other status not listed here
    /// (including a 403 that is not `pairing_refused`).
    Server(u16),
    /// From the moment the request is handed to the connection, a failure or
    /// timeout before a complete answer arrived. This includes the narrow case
    /// where the connection died before any request byte left; that errs in
    /// the safe direction. The device MAY have been
    /// paired: its token is then lost, and the host has to open a new pairing
    /// and revoke the orphaned device.
    Interrupted,
    /// The timeout fired before the request was sent; nothing was paired.
    Timeout,
    /// A 200 whose body is not a valid [`PairResponse`], or a body over the
    /// size cap. A 200 with an unusable body also means the device may have
    /// been paired. The message never quotes the body.
    Protocol(String),
}

impl fmt::Display for PairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEndpoint(m) => write!(f, "invalid remote skeind endpoint: {m}"),
            Self::Io(e) => write!(f, "cannot reach the remote skeind: {e}"),
            Self::KeyMismatch => f.write_str(
                "the remote host presents a different key than the pairing string names; \
                 the code was not sent",
            ),
            Self::Tls(m) => write!(f, "TLS handshake with the remote skeind failed: {m}"),
            Self::Refused => f.write_str(
                "the remote skeind refused the pairing code (no open pairing, wrong or expired); \
                 open a new pairing on the host",
            ),
            Self::InvalidName => f.write_str(
                "the remote skeind does not accept this device name; the code is still valid, \
                 try another name",
            ),
            Self::BadRequest => {
                f.write_str("the remote skeind rejected the pairing request as malformed")
            }
            Self::RateLimited {
                retry_after: Some(d),
            } => write!(
                f,
                "the remote skeind is rate limiting this address; retry in {} s",
                d.as_secs()
            ),
            Self::RateLimited { retry_after: None } => {
                f.write_str("the remote skeind is rate limiting this address")
            }
            Self::Server(status) => write!(
                f,
                "the remote skeind answered the pairing with HTTP {status}"
            ),
            Self::Interrupted => f.write_str(
                "the connection failed after the pairing request was sent; this device may have \
                 been paired, so check the host's device list and revoke it before pairing again",
            ),
            Self::Timeout => {
                f.write_str("the remote skeind did not answer in time; nothing was paired")
            }
            Self::Protocol(m) => write!(f, "the remote skeind broke the pairing protocol: {m}"),
        }
    }
}

impl std::error::Error for PairError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<ConnectError> for PairError {
    /// The errors `open_tls` can produce, all before any request byte.
    fn from(e: ConnectError) -> Self {
        match e {
            ConnectError::Io(e) => Self::Io(e),
            ConnectError::KeyMismatch => Self::KeyMismatch,
            other => Self::Tls(other.to_string()),
        }
    }
}

/// Pairs this device with the host at `addr` (`host:port`) whose TLS key
/// hashes to `key_hash`, using the one-time `code`. Both come from
/// `skein_proto::devices::parse_pairing_string`. One attempt, no retry.
///
/// # Errors
///
/// See [`PairError`]; `Interrupted` and a `Protocol` 200 mean the device may
/// have been paired anyway.
pub async fn pair(
    addr: &str,
    key_hash: &str,
    code: &str,
    device_name: Option<&str>,
) -> Result<PairResponse, PairError> {
    let invalid = |m: &str| PairError::InvalidEndpoint(m.to_string());
    let pin = KeyPin::parse(key_hash)
        .ok_or_else(|| invalid("the key hash is not 64 lowercase hex characters"))?;
    if addr.trim().is_empty() {
        return Err(invalid("the address is empty"));
    }
    let body = serde_json::to_vec(&PairRequest {
        code: code.to_string(),
        device_name: device_name.map(str::to_string),
    })
    .map_err(|_| PairError::Protocol("the request could not be encoded".to_string()))?;
    let tls = tls::pinned(pin).map_err(|e| PairError::Tls(e.to_string()))?;

    // Set just before the request is handed to hyper: from then on a failure
    // may have followed a written request.
    let sent = AtomicBool::new(false);
    match tokio::time::timeout(PAIR_TIMEOUT, attempt(addr, &tls, body, &sent)).await {
        Ok(result) => result,
        Err(_) if sent.load(Ordering::SeqCst) => Err(PairError::Interrupted),
        Err(_) => Err(PairError::Timeout),
    }
}

async fn attempt(
    addr: &str,
    tls: &tls::PinnedTls,
    body: Vec<u8>,
    sent: &AtomicBool,
) -> Result<PairResponse, PairError> {
    // The pin is verified inside the handshake, so a wrong key fails here and
    // the body is never written to that connection.
    let stream = open_tls(addr, tls).await?;
    let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .map_err(|e| PairError::Io(io::Error::other(e)))?;
    // Ends with the request: the server closes after its one answer.
    let driver = tokio::spawn(async move {
        let _ = conn.await;
    });
    let result = exchange(&mut sender, addr, body, sent).await;
    driver.abort();
    result
}

async fn exchange(
    sender: &mut hyper::client::conn::http1::SendRequest<Full<Bytes>>,
    addr: &str,
    body: Vec<u8>,
    sent: &AtomicBool,
) -> Result<PairResponse, PairError> {
    let request = Request::builder()
        .method(Method::POST)
        .uri("/pair")
        .header(HOST, addr)
        .header(CONTENT_TYPE, "application/json")
        .header(CONTENT_LENGTH, body.len())
        .header(CONNECTION, "close")
        .body(Full::new(Bytes::from(body)))
        .map_err(|_| PairError::InvalidEndpoint("the address is not usable".to_string()))?;

    // Interrupted starts here, from the moment the request is handed to the
    // connection: a `send_request` error is also reported as Interrupted when
    // the connection died before any request byte left. That errs in the safe
    // direction (the caller is told the device may have been paired).
    sent.store(true, Ordering::SeqCst);
    let response = sender
        .send_request(request)
        .await
        .map_err(|_| PairError::Interrupted)?;
    let status = response.status().as_u16();
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let bytes = match Limited::new(response.into_body(), MAX_RESPONSE_BODY)
        .collect()
        .await
    {
        Ok(collected) => collected.to_bytes(),
        Err(e)
            if e.downcast_ref::<http_body_util::LengthLimitError>()
                .is_some() =>
        {
            return Err(PairError::Protocol(
                "the answer is larger than allowed".to_string(),
            ));
        }
        Err(_) => return Err(PairError::Interrupted),
    };
    map_answer(status, retry_after.as_deref(), &bytes)
}

/// The server's answer as an error: the status, the `Retry-After` header
/// value and the whole body in, the result out. Pure.
pub(crate) fn map_answer(
    status: u16,
    retry_after: Option<&str>,
    body: &[u8],
) -> Result<PairResponse, PairError> {
    match status {
        200 => serde_json::from_slice::<PairResponse>(body).map_err(|_| {
            // A serde message can quote its input, which holds the token.
            PairError::Protocol("the 200 answer is not a pairing response".to_string())
        }),
        403 if error_code(body).as_deref() == Some("pairing_refused") => Err(PairError::Refused),
        400 => Err(if error_code(body).as_deref() == Some("invalid_name") {
            PairError::InvalidName
        } else {
            PairError::BadRequest
        }),
        429 => Err(PairError::RateLimited {
            retry_after: retry_after
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs),
        }),
        other => Err(PairError::Server(other)),
    }
}

/// The `error` string of a `{"error": "..."}` body, if it is one.
fn error_code(body: &[u8]) -> Option<String> {
    let value: serde_json::Value = serde_json::from_slice(body).ok()?;
    value.get("error")?.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests;
