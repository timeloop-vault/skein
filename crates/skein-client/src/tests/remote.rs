//! The remote connect path without TLS: the `Client` over the WebSocket pump
//! against a scripted server, plus the endpoint validation.

use std::sync::Arc;
use std::time::Duration;

use futures_util::SinkExt;
use skein_proto::wire::{Endpoint, Hello, RemoteEndpoint};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::{accept_async, client_async};

use super::plain_request;
use crate::connect::DaemonInfo;
use crate::tls::KeyPin;
use crate::ws_stream::{CloseReason, ReasonSlot, Timings, pump};
use crate::{Client, ConnectError};

async fn client_over_pump() -> (
    Client,
    tokio_tungstenite::WebSocketStream<tokio::io::DuplexStream>,
) {
    let (c, s) = tokio::io::duplex(1 << 20);
    let (client, server) = tokio::join!(client_async("ws://test/ws", c), accept_async(s));
    let (ws, _) = client.unwrap();
    let (app, pump_end) = tokio::io::duplex(crate::ws_stream::PIPE_CAPACITY);
    let reason: ReasonSlot = Arc::default();
    tokio::spawn(pump(ws, pump_end, Timings::default(), Arc::clone(&reason)));
    let info = DaemonInfo {
        build: "test".into(),
        instance_id: "i".into(),
        daemon_id: "d".into(),
        host_name: "h".into(),
        os: None,
    };
    (Client::from_stream_with(app, info, reason), server.unwrap())
}

async fn closed(client: &Client) {
    tokio::time::timeout(Duration::from_secs(5), client.closed())
        .await
        .expect("connection stayed open");
}

#[tokio::test]
async fn a_revoked_close_is_readable_once_closed_resolves() {
    let (client, mut server) = client_over_pump().await;
    let answer = client.request(plain_request());
    assert!(client.close_reason().is_none());
    server
        .send(Message::Close(Some(CloseFrame {
            code: CloseCode::Policy,
            reason: "revoked".into(),
        })))
        .await
        .unwrap();
    closed(&client).await;
    assert_eq!(client.close_reason(), Some(CloseReason::Revoked));
    assert_eq!(answer.await.unwrap_err(), "daemon connection closed");
}

#[tokio::test]
async fn a_replaced_close_is_readable_on_a_live_client() {
    let (client, mut server) = client_over_pump().await;
    let answer = client.request(plain_request());
    server
        .send(Message::Close(Some(CloseFrame {
            code: CloseCode::Policy,
            reason: "replaced".into(),
        })))
        .await
        .unwrap();
    closed(&client).await;
    assert_eq!(client.close_reason(), Some(CloseReason::Replaced));
    assert_eq!(answer.await.unwrap_err(), crate::CONNECTION_CLOSED);
}

#[tokio::test]
async fn a_network_drop_has_no_close_reason() {
    let (client, server) = client_over_pump().await;
    drop(server);
    closed(&client).await;
    assert_eq!(client.close_reason(), None);
}

#[tokio::test]
async fn a_dropped_client_closes_the_websocket() {
    use futures_util::StreamExt;
    let (client, mut server) = client_over_pump().await;
    drop(client);
    let end = tokio::time::timeout(Duration::from_secs(5), server.next())
        .await
        .expect("the socket stayed open");
    assert!(matches!(end, None | Some(Ok(Message::Close(_)) | Err(_))));
}

#[tokio::test]
async fn a_close_during_the_hello_is_reported_as_closed() {
    for (text, want) in [
        ("revoked", CloseReason::Revoked),
        ("expired", CloseReason::Expired),
        ("replaced", CloseReason::Replaced),
    ] {
        let (c, s) = tokio::io::duplex(1 << 20);
        let (client, server) = tokio::join!(client_async("ws://test/ws", c), accept_async(s));
        let (ws, _) = client.unwrap();
        let mut server = server.unwrap();
        // Reads nothing: closes as soon as the socket is up.
        server
            .send(Message::Close(Some(CloseFrame {
                code: CloseCode::Policy,
                reason: text.into(),
            })))
            .await
            .unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(5),
            crate::remote::hello_over_pump(ws, &hello()),
        )
        .await
        .expect("the hello hung");
        let Err(err) = result else {
            panic!("the hello succeeded");
        };
        assert!(
            matches!(err, ConnectError::Closed(r) if r == want),
            "{err:?}"
        );
        assert!(
            err.to_string()
                .starts_with("the host closed the connection")
        );
    }
}

fn remote(addr: &str, key_hash: &str) -> Endpoint {
    Endpoint::Remote(RemoteEndpoint {
        addr: addr.into(),
        key_hash: key_hash.into(),
        token: "sekrit-token-value".into(),
    })
}

fn hello() -> Hello {
    Hello::new(skein_proto::wire::ClientKind::Tray, Vec::new())
}

#[tokio::test]
async fn a_bad_endpoint_is_invalid_and_never_names_the_token() {
    let good = "ab".repeat(32);
    for endpoint in [
        remote("127.0.0.1:1", "nothex"),
        remote("127.0.0.1:1", &"AB".repeat(32)),
        remote("", &good),
    ] {
        let Err(err) = Client::connect(&endpoint, hello()).await else {
            panic!("connected");
        };
        assert!(matches!(err, ConnectError::InvalidEndpoint(_)), "{err:?}");
        assert!(!format!("{err} {err:?}").contains("sekrit"));
    }
}

#[test]
fn a_tls_config_that_cannot_be_built_is_a_setup_error() {
    let mut provider = (*crate::tls::ring_provider()).clone();
    provider.cipher_suites = Vec::new();
    let pin = KeyPin::parse(&"ab".repeat(32)).unwrap();
    let Err(err) = crate::remote::setup_tls(&Arc::new(provider), pin) else {
        panic!("built a config without cipher suites");
    };
    assert!(matches!(err, ConnectError::TlsSetup(_)), "{err:?}");
}

#[tokio::test]
async fn a_handshake_that_fails_for_another_reason_than_the_pin_is_tls() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let server = tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        tcp.write_all(b"this is not TLS\r\n\r\n").await.unwrap();
        // Read to the end, so the close is not a reset that hides the bytes.
        let _ = tcp.read_to_end(&mut Vec::new()).await;
    });
    let Err(err) = Client::connect(&remote(&addr, &"ab".repeat(32)), hello()).await else {
        panic!("connected");
    };
    assert!(matches!(err, ConnectError::Tls(_)), "{err:?}");
    server.await.unwrap();
}
