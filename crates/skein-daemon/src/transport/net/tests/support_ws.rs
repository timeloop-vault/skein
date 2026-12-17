//! A WebSocket client that speaks Skein frames and keeps what it saw of the
//! message layer (#978): how many binary messages arrived, how many pings,
//! and how the connection was closed.

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use skein_proto::wire::{FrameHeader, FrameKind, HEADER_LEN, decode_response};
use skein_proto::{PROTO_VERSION, Request, Response};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{WebSocketStream, client_async};

use super::support::Net;
use crate::transport::tests::support::{app_hello, within};

pub type Ws = WebSocketStream<TlsStream<TcpStream>>;

/// One frame as bytes: the 9-byte header, then the payload.
pub fn frame_bytes(kind: FrameKind, channel: u32, payload: &[u8]) -> Vec<u8> {
    let len = u32::try_from(payload.len()).unwrap();
    let mut b = vec![kind as u8];
    b.extend_from_slice(&channel.to_be_bytes());
    b.extend_from_slice(&len.to_be_bytes());
    b.extend_from_slice(payload);
    b
}

pub fn hello_bytes() -> Vec<u8> {
    frame_bytes(
        FrameKind::Hello,
        0,
        &serde_json::to_vec(&app_hello()).unwrap(),
    )
}

pub fn request_bytes(channel: u32, request: &Request) -> Vec<u8> {
    frame_bytes(
        FrameKind::Request,
        channel,
        &serde_json::to_vec(request).unwrap(),
    )
}

/// The hello of a client one protocol version ahead.
pub fn future_hello_bytes() -> Vec<u8> {
    let hello = json!({"protoVersion": PROTO_VERSION + 1, "clientKind": "hologram"});
    frame_bytes(FrameKind::Hello, 0, &serde_json::to_vec(&hello).unwrap())
}

/// The upgrade, failing with the error when the server refuses it.
pub async fn try_ws(net: &Net, token: &str) -> Result<Ws, tungstenite::Error> {
    let mut request = format!("ws://{}/ws", net.addr)
        .into_client_request()
        .unwrap();
    request
        .headers_mut()
        .insert("authorization", format!("Bearer {token}").parse().unwrap());
    let tls = net.try_tls().await.map_err(tungstenite::Error::Io)?;
    client_async(request, tls).await.map(|(ws, _)| ws)
}

pub struct FrameWs {
    pub ws: Ws,
    buf: Vec<u8>,
    /// Binary messages received.
    pub binary: usize,
    /// The size of the largest binary message received.
    pub largest: usize,
    /// Pings received.
    pub pings: usize,
    /// The code of the Close message that arrived, if it carried one.
    pub closed_with: Option<u16>,
}

impl FrameWs {
    pub fn new(ws: Ws) -> Self {
        Self {
            ws,
            buf: Vec::new(),
            binary: 0,
            largest: 0,
            pings: 0,
            closed_with: None,
        }
    }

    pub async fn connect(net: &Net, token: &str) -> Self {
        Self::new(try_ws(net, token).await.unwrap())
    }

    /// Connects and completes the hello.
    pub async fn hello(net: &Net, token: &str) -> Self {
        let mut c = Self::connect(net, token).await;
        c.send(hello_bytes()).await;
        let (h, payload) = c.next_frame().await.expect("a hello reply");
        assert_eq!(h.kind, FrameKind::HelloReply);
        let reply: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(reply["status"], "ok");
        c
    }

    /// One binary message; a failed send (the server already left) is
    /// ignored, the caller asserts on what it then sees.
    pub async fn send(&mut self, bytes: Vec<u8>) {
        let _ = self.ws.send(Message::binary(bytes)).await;
    }

    /// Applies one message to the buffers; false when the stream is over.
    fn take(&mut self, message: Option<Result<Message, tungstenite::Error>>) -> bool {
        match message {
            Some(Ok(Message::Binary(b))) => {
                self.binary += 1;
                self.largest = self.largest.max(b.len());
                self.buf.extend_from_slice(&b);
                true
            }
            Some(Ok(Message::Ping(_))) => {
                self.pings += 1;
                true
            }
            Some(Ok(Message::Pong(_) | Message::Frame(_))) => true,
            Some(Ok(Message::Text(t))) => panic!("a text message from the server: {t}"),
            Some(Ok(Message::Close(frame))) => {
                self.closed_with = frame.map(|f| u16::from(f.code));
                false
            }
            Some(Err(_)) | None => false,
        }
    }

    fn buffered_frame(&mut self) -> Option<(FrameHeader, Vec<u8>)> {
        let head: [u8; HEADER_LEN] = self.buf.get(..HEADER_LEN)?.try_into().unwrap();
        let header = FrameHeader::decode(&head).unwrap();
        let total = HEADER_LEN + header.len as usize;
        if self.buf.len() < total {
            return None;
        }
        let payload = self.buf[HEADER_LEN..total].to_vec();
        self.buf.drain(..total);
        Some((header, payload))
    }

    /// The next whole frame, however many messages carry it; `None` when the
    /// connection ended first.
    pub async fn next_frame(&mut self) -> Option<(FrameHeader, Vec<u8>)> {
        loop {
            if let Some(frame) = self.buffered_frame() {
                return Some(frame);
            }
            let message = within("a websocket message", self.ws.next()).await;
            if !self.take(message) {
                return None;
            }
        }
    }

    pub async fn response(&mut self) -> (u32, Response) {
        let (h, payload) = self.next_frame().await.expect("a response frame");
        (h.channel, decode_response(h.kind, &payload).unwrap())
    }

    /// Reads for `span` (driving pongs) and returns how long it ran; fails
    /// when the connection ended first.
    pub async fn read_for(&mut self, span: Duration) {
        let end = Instant::now() + span;
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            if let Ok(message) = tokio::time::timeout(left, self.ws.next()).await {
                assert!(self.take(message), "the connection ended early");
            }
        }
    }

    /// Reads until the connection ends and returns the close code, if any.
    pub async fn until_end(&mut self) -> Option<u16> {
        while let Some(message) = within("the connection ends", self.ws.next()).await {
            if !self.take(Some(message)) {
                break;
            }
        }
        self.closed_with
    }
}
