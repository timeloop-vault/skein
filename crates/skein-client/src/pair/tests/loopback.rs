//! `pair` against a scripted HTTPS server on loopback.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;

use super::{CODE, TOKEN, assert_no_secrets, ok_body};
use crate::pair::{PairError, pair};
use crate::tls::tests::{acceptor, cert_for, key};

/// What the server saw of the one request.
struct Seen {
    head: String,
    body: Vec<u8>,
}

struct Server {
    addr: SocketAddr,
    key_hash: String,
    seen: mpsc::UnboundedReceiver<Seen>,
}

fn hash_of(key: &rcgen::KeyPair) -> String {
    use rcgen::PublicKeyData as _;
    use std::fmt::Write as _;
    let hash = ring::digest::digest(&ring::digest::SHA256, &key.subject_public_key_info());
    hash.as_ref().iter().fold(String::new(), |mut s, b| {
        write!(s, "{b:02x}").unwrap();
        s
    })
}

fn tls_for(key: &rcgen::KeyPair) -> TlsAcceptor {
    acceptor(cert_for(key, "skeind", (2020, 1, 1), (2120, 1, 1)), key)
}

/// One connection: TLS accept, read the whole request, hand it over, write
/// `reply` (a clean close after it when `close`, else just drop).
async fn serve(acceptor: TlsAcceptor, key_hash: String, reply: Vec<u8>, close: bool) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, seen) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        let (tcp, _) = listener.accept().await.unwrap();
        let Ok(mut tls) = acceptor.accept(tcp).await else {
            return;
        };
        let mut buf = Vec::new();
        let head_end = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            let mut chunk = [0u8; 1024];
            let n = tls.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&chunk[..n]);
        };
        let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
        let len = head
            .lines()
            .find_map(|l| {
                l.to_ascii_lowercase()
                    .strip_prefix("content-length:")
                    .map(str::to_string)
            })
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        while buf.len() < head_end + len {
            let mut chunk = [0u8; 1024];
            let n = tls.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                return;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let body = buf[head_end..head_end + len].to_vec();
        let _ = tx.send(Seen { head, body });
        let _ = tls.write_all(&reply).await;
        let _ = tls.flush().await;
        if close {
            let _ = tls.shutdown().await;
        }
    });
    Server {
        addr,
        key_hash,
        seen,
    }
}

fn http(status_line: &str, extra: &str, body: &str) -> Vec<u8> {
    format!(
        "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}Connection: close\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

/// A server with a fresh key that answers with `reply`.
async fn answering(reply: Vec<u8>) -> Server {
    let k = key();
    serve(tls_for(&k), hash_of(&k), reply, true).await
}

async fn run(s: &Server, name: Option<&str>) -> Result<crate::pair::PairResponse, PairError> {
    pair(&s.addr.to_string(), &s.key_hash, CODE, name).await
}

async fn err_for(reply: Vec<u8>) -> PairError {
    let s = answering(reply).await;
    let e = run(&s, Some("laptop")).await.unwrap_err();
    assert_no_secrets(&e);
    e
}

#[tokio::test]
async fn a_200_is_the_pairing_and_the_request_is_a_json_post() {
    let mut s = answering(http("200 OK", "", &ok_body())).await;
    let r = run(&s, Some("my laptop")).await.unwrap();
    assert_eq!((r.device_id.as_str(), r.token.as_str()), ("dev-1", TOKEN));
    assert_eq!(
        (r.daemon_id.as_str(), r.host_name.as_str()),
        ("daemon-1", "host-1")
    );

    let seen = s.seen.recv().await.unwrap();
    let first = seen.head.lines().next().unwrap();
    assert_eq!(first, "POST /pair HTTP/1.1");
    assert!(
        seen.head
            .to_ascii_lowercase()
            .contains("content-type: application/json\r\n"),
        "{}",
        seen.head
    );
    let json: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
    assert_eq!(json["code"], CODE);
    assert_eq!(json["deviceName"], "my laptop");
}

#[tokio::test]
async fn no_device_name_means_no_device_name_key() {
    let mut s = answering(http("200 OK", "", &ok_body())).await;
    run(&s, None).await.unwrap();
    let seen = s.seen.recv().await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&seen.body).unwrap();
    assert_eq!(json["code"], CODE);
    assert!(
        json.as_object().unwrap().get("deviceName").is_none(),
        "{json}"
    );
}

#[tokio::test]
async fn refusals_and_statuses_map_to_their_errors() {
    let refused = err_for(http("403 Forbidden", "", r#"{"error":"pairing_refused"}"#)).await;
    assert!(matches!(refused, PairError::Refused), "{refused:?}");

    let name = err_for(http("400 Bad Request", "", r#"{"error":"invalid_name"}"#)).await;
    assert!(matches!(name, PairError::InvalidName), "{name:?}");

    let bare = err_for(http("400 Bad Request", "", "")).await;
    assert!(matches!(bare, PairError::BadRequest), "{bare:?}");

    let limited = err_for(http("429 Too Many Requests", "Retry-After: 7\r\n", "")).await;
    assert!(
        matches!(limited, PairError::RateLimited { retry_after } if retry_after == Some(Duration::from_secs(7))),
        "{limited:?}"
    );

    let server = err_for(http("500 Internal Server Error", "", "")).await;
    assert!(matches!(server, PairError::Server(500)), "{server:?}");
}

#[tokio::test]
async fn a_wrong_key_hash_is_a_key_mismatch_and_nothing_is_sent() {
    let (served, other) = (key(), key());
    let mut s = serve(
        tls_for(&served),
        hash_of(&other),
        http("200 OK", "", &ok_body()),
        true,
    )
    .await;
    let e = run(&s, Some("laptop")).await.unwrap_err();
    assert!(matches!(e, PairError::KeyMismatch), "{e:?}");
    assert_no_secrets(&e);
    // The server task ended without ever seeing an HTTP request.
    assert!(s.seen.recv().await.is_none());
}

#[tokio::test]
async fn a_dropped_connection_after_the_request_is_interrupted() {
    let k = key();
    let mut s = serve(tls_for(&k), hash_of(&k), Vec::new(), false).await;
    let e = run(&s, Some("laptop")).await.unwrap_err();
    assert!(matches!(e, PairError::Interrupted), "{e:?}");
    assert_no_secrets(&e);
    // It did read the whole request first.
    assert!(s.seen.recv().await.is_some());
}

#[tokio::test]
async fn a_half_body_then_a_drop_is_interrupted() {
    let k = key();
    let half = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 100\r\nConnection: close\r\n\r\n{}",
        &ok_body()[..50]
    );
    let s = serve(tls_for(&k), hash_of(&k), half.into_bytes(), false).await;
    let e = run(&s, Some("laptop")).await.unwrap_err();
    assert!(matches!(e, PairError::Interrupted), "{e:?}");
    assert_no_secrets(&e);
}

#[tokio::test]
async fn a_body_over_the_cap_is_a_protocol_fault() {
    let body = format!("{TOKEN}{CODE}{}", "a".repeat(20_000));
    let e = err_for(http("200 OK", "", &body)).await;
    assert!(matches!(e, PairError::Protocol(_)), "{e:?}");
}

#[tokio::test]
async fn a_200_that_is_not_a_pairing_is_a_protocol_fault() {
    let e = err_for(http("200 OK", "", &format!(r#"{{"token":"{TOKEN}""#))).await;
    assert!(matches!(e, PairError::Protocol(_)), "{e:?}");
}

#[tokio::test]
async fn nothing_listening_is_an_io_error() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let k = key();
    let e = pair(&addr.to_string(), &hash_of(&k), CODE, Some("laptop"))
        .await
        .unwrap_err();
    assert!(matches!(e, PairError::Io(_)), "{e:?}");
    assert_no_secrets(&e);
}

#[tokio::test]
async fn an_unusable_endpoint_is_invalid_and_nothing_is_dialled() {
    let good = hash_of(&key());
    for (addr, hash) in [
        ("127.0.0.1:1", "not-a-hash"),
        ("127.0.0.1:1", ""),
        ("127.0.0.1:1", good.to_uppercase().as_str()),
        ("", good.as_str()),
        ("   ", good.as_str()),
    ] {
        let e = pair(addr, hash, CODE, None).await.unwrap_err();
        assert!(
            matches!(e, PairError::InvalidEndpoint(_)),
            "{addr:?} {hash:?}: {e:?}"
        );
        assert_no_secrets(&e);
    }
}

/// A server that accepts TCP and never speaks: the 15 s timeout fires before
/// the request is sent, so nothing was paired. Virtual time; the runtime
/// jumps to the deadline when it is idle.
#[tokio::test(start_paused = true)]
async fn a_silent_server_times_out_before_anything_is_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hold = tokio::spawn(async move {
        let (_tcp, _) = listener.accept().await.unwrap();
        std::future::pending::<()>().await;
    });
    let e = pair(&addr.to_string(), &hash_of(&key()), CODE, Some("laptop"))
        .await
        .unwrap_err();
    hold.abort();
    assert!(matches!(e, PairError::Timeout), "{e:?}");
    assert_no_secrets(&e);
}
