use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::{WebSocketStream, accept_async, client_async};

use super::{CloseReason, ReasonSlot, Timings, pump};

type Server = WebSocketStream<DuplexStream>;

struct Rig {
    server: Server,
    app: DuplexStream,
    reason: ReasonSlot,
    pump: JoinHandle<()>,
}

fn fast() -> Timings {
    Timings {
        write_chunk: 1000,
        ..Timings::default()
    }
}

async fn rig(timings: Timings) -> Rig {
    let (c, s) = tokio::io::duplex(1 << 20);
    let (client, server) = tokio::join!(client_async("ws://test/ws", c), accept_async(s));
    let (ws, _) = client.expect("client upgrade");
    let (app, pump_end) = tokio::io::duplex(super::PIPE_CAPACITY);
    let reason: ReasonSlot = Arc::default();
    let pump = tokio::spawn(pump(ws, pump_end, timings, Arc::clone(&reason)));
    Rig {
        server: server.expect("server accept"),
        app,
        reason,
        pump,
    }
}

async fn next(server: &mut Server) -> Option<Message> {
    use futures_util::StreamExt;
    tokio::time::timeout(Duration::from_secs(100), server.next())
        .await
        .expect("server heard nothing")
        .and_then(Result::ok)
}

async fn send(server: &mut Server, message: Message) {
    use futures_util::SinkExt;
    server.send(message).await.expect("server send");
}

/// Reads the app end until EOF.
async fn eof(app: &mut DuplexStream) {
    let mut buf = [0u8; 16];
    let n = tokio::time::timeout(Duration::from_secs(100), app.read(&mut buf))
        .await
        .expect("pipe stayed open")
        .unwrap_or(0);
    assert_eq!(n, 0, "expected EOF");
}

fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

#[tokio::test]
async fn bytes_to_the_server_arrive_as_small_binary_messages() {
    let mut r = rig(fast()).await;
    let data = pattern(10_007);
    r.app.write_all(&data).await.unwrap();
    let mut got = Vec::new();
    while got.len() < data.len() {
        match next(&mut r.server).await {
            Some(Message::Binary(b)) => {
                assert!(b.len() <= 1000, "message of {} bytes", b.len());
                got.extend_from_slice(&b);
            }
            Some(Message::Ping(_)) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(got, data);
}

#[tokio::test]
async fn server_messages_reassemble_at_any_boundary() {
    let mut r = rig(fast()).await;
    let data = pattern(5000);
    let cuts = [1, 1, 7, 1000, 1, 2500, 1490];
    let mut at = 0;
    for len in cuts {
        send(
            &mut r.server,
            Message::Binary(data[at..at + len].to_vec().into()),
        )
        .await;
        at += len;
    }
    assert_eq!(at, data.len());
    let mut got = vec![0u8; data.len()];
    tokio::time::timeout(Duration::from_secs(5), r.app.read_exact(&mut got))
        .await
        .expect("timed out")
        .unwrap();
    assert_eq!(got, data);
}

#[tokio::test]
async fn a_server_ping_gets_a_pong_while_the_client_is_idle() {
    let mut r = rig(fast()).await;
    send(&mut r.server, Message::Ping(b"hi".to_vec().into())).await;
    match next(&mut r.server).await {
        Some(Message::Pong(p)) => assert_eq!(&p[..], b"hi"),
        other => panic!("expected a pong, got {other:?}"),
    }
}

#[tokio::test(start_paused = true)]
async fn the_client_pings_on_its_interval() {
    let mut r = rig(Timings::default()).await;
    let started = tokio::time::Instant::now();
    match next(&mut r.server).await {
        Some(Message::Ping(_)) => {}
        other => panic!("expected a ping, got {other:?}"),
    }
    assert_eq!(started.elapsed().as_secs(), 20);
}

#[tokio::test(start_paused = true)]
async fn a_silent_server_ends_the_pump_after_the_silence_timeout() {
    let mut r = rig(Timings::default()).await;
    let started = tokio::time::Instant::now();
    eof(&mut r.app).await;
    assert_eq!(started.elapsed().as_secs(), 60);
    assert!(r.reason.get().is_none());
    r.pump.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_server_that_answers_pings_keeps_the_pump_alive() {
    use futures_util::{SinkExt, StreamExt};
    let r = rig(Timings::default()).await;
    let mut server = r.server;
    let answering = tokio::spawn(async move {
        while let Some(Ok(message)) = server.next().await {
            if let Message::Ping(p) = message
                && server.send(Message::Pong(p)).await.is_err()
            {
                break;
            }
        }
    });
    tokio::time::sleep(Duration::from_secs(300)).await;
    assert!(!r.pump.is_finished());
    answering.abort();
}

#[tokio::test]
async fn a_text_message_ends_the_pump() {
    let mut r = rig(fast()).await;
    send(&mut r.server, Message::text("hello")).await;
    eof(&mut r.app).await;
    match next(&mut r.server).await {
        Some(Message::Close(Some(f))) => assert_eq!(f.code, CloseCode::Unsupported),
        other => panic!("expected a close, got {other:?}"),
    }
    assert!(r.reason.get().is_none());
}

#[tokio::test]
async fn close_reasons() {
    let cases: [(CloseCode, &str, Option<CloseReason>); 6] = [
        (CloseCode::Policy, "revoked", Some(CloseReason::Revoked)),
        (CloseCode::Policy, "expired", Some(CloseReason::Expired)),
        (CloseCode::Policy, "replaced", Some(CloseReason::Replaced)),
        (CloseCode::Policy, "other", None),
        (CloseCode::Normal, "revoked", None),
        (CloseCode::Policy, "Revoked", None),
    ];
    for (code, text, expected) in cases {
        let mut r = rig(fast()).await;
        let frame = CloseFrame {
            code,
            reason: text.into(),
        };
        send(&mut r.server, Message::Close(Some(frame))).await;
        eof(&mut r.app).await;
        assert_eq!(r.reason.get().copied(), expected, "{code:?} {text}");
    }
}

#[tokio::test]
async fn a_dropped_connection_has_no_reason() {
    let mut r = rig(fast()).await;
    drop(r.server);
    eof(&mut r.app).await;
    assert!(r.reason.get().is_none());
    r.pump.await.unwrap();
}

#[tokio::test]
async fn dropping_the_pipe_makes_the_server_see_a_close() {
    let mut r = rig(fast()).await;
    drop(r.app);
    match next(&mut r.server).await {
        Some(Message::Close(_)) | None => {}
        other => panic!("expected a close, got {other:?}"),
    }
    tokio::time::timeout(Duration::from_secs(5), r.pump)
        .await
        .expect("pump did not end")
        .unwrap();
}
