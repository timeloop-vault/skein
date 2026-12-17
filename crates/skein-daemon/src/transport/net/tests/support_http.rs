//! Hand-written HTTP and WebSocket bytes for the network listener tests
//! (#978): what a client that is not a WebSocket library sends.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::support::Net;
use crate::transport::tests::support::within;

/// One parsed HTTP/1.1 answer.
pub struct HttpAnswer {
    pub status: u16,
    /// Lower-cased names, in order, `date` left out (it differs per answer).
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpAnswer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

/// A `GET`-or-other request head with the WebSocket upgrade headers, ended by
/// the blank line. `auth` is the whole `Authorization` value.
pub fn upgrade_head(method: &str, path: &str, auth: Option<&str>) -> String {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: skeind\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
         Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n"
    );
    if let Some(auth) = auth {
        head.push_str("Authorization: ");
        head.push_str(auth);
        head.push_str("\r\n");
    }
    head.push_str("\r\n");
    head
}

/// Parses everything up to the connection's end as one HTTP answer.
pub fn parse_answer(raw: &[u8]) -> HttpAnswer {
    let end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or_else(|| panic!("no HTTP head in {:?}", String::from_utf8_lossy(raw)));
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse().ok())
        .expect("a status line");
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .filter(|(n, _)| n != "date")
        .collect();
    HttpAnswer {
        status,
        headers,
        body: raw[end + 4..].to_vec(),
    }
}

/// Reads until the peer ends the connection (a reset counts), failing the
/// test when it does not within the usual limit.
pub async fn read_to_end_lenient<R: AsyncReadExt + Unpin>(r: &mut R) -> Vec<u8> {
    within("the server ends the connection", async {
        let mut all = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match r.read(&mut buf).await {
                Ok(0) | Err(_) => return all,
                Ok(n) => all.extend_from_slice(&buf[..n]),
            }
        }
    })
    .await
}

/// Sends `bytes` over a fresh TLS connection and returns the answer, after
/// the server closed the connection (one request per connection).
pub async fn exchange(net: &Net, bytes: &[u8]) -> HttpAnswer {
    let (answer, _) = exchange_raw(net, bytes).await;
    answer
}

/// [`exchange`], also returning every byte received.
pub async fn exchange_raw(net: &Net, bytes: &[u8]) -> (HttpAnswer, Vec<u8>) {
    let mut tls = net.tls().await;
    tls.write_all(bytes).await.unwrap();
    tls.flush().await.unwrap();
    let raw = read_to_end_lenient(&mut tls).await;
    (parse_answer(&raw), raw)
}

/// [`exchange`] for a request the server may answer and close before it has
/// read everything: a failed write or flush is ignored and the read is
/// tolerant, so the answer is judged by what arrived, not by a reset race.
pub async fn exchange_early_close(net: &Net, bytes: &[u8]) -> HttpAnswer {
    let mut tls = net.tls().await;
    let _ = tls.write_all(bytes).await;
    let _ = tls.flush().await;
    parse_answer(&read_to_end_lenient(&mut tls).await)
}

/// Upgrades by hand over TLS and returns the stream, positioned after the
/// `101` head (bytes of a first server frame that came with it are dropped).
pub async fn raw_upgrade(
    net: &Net,
    token: &str,
) -> tokio_rustls::client::TlsStream<tokio::net::TcpStream> {
    let mut tls = net.tls().await;
    let head = upgrade_head("GET", "/ws", Some(&format!("Bearer {token}")));
    tls.write_all(head.as_bytes()).await.unwrap();
    let mut got = Vec::new();
    let mut buf = [0u8; 1024];
    while !got.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = within("101 head", tls.read(&mut buf)).await.unwrap();
        assert!(
            n > 0,
            "closed before the 101: {:?}",
            String::from_utf8_lossy(&got)
        );
        got.extend_from_slice(&buf[..n]);
    }
    assert_eq!(parse_answer(&got).status, 101);
    tls
}

/// A client-to-server WebSocket frame, FIN set, mask key all zero (valid:
/// the key only has to be present).
pub fn masked_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0x80 | opcode];
    match payload.len() {
        n if n < 126 => f.push(0x80 | u8::try_from(n).unwrap()),
        n => {
            f.push(0x80 | 0x7e);
            f.extend_from_slice(&u16::try_from(n).unwrap().to_be_bytes());
        }
    }
    f.extend_from_slice(&[0, 0, 0, 0]);
    f.extend_from_slice(payload);
    f
}

/// Waits until `cond` holds, polling; fails the test after `within`'s limit.
pub async fn eventually(what: &str, cond: impl Fn() -> bool) {
    within(what, async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
}
