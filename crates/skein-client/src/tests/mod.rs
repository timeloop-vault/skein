//! Tests drive a `Client` over an in-memory duplex against a scripted fake
//! daemon that reads and writes raw frames. The hello is not part of it
//! (`Client::from_stream` takes a handshaken stream).

mod basics;
mod calls;
mod hello;
mod remote;
mod streams;
mod subscribe;

use std::time::Duration;

use serde_json::Value;
use skein_proto::request::{GitRequest, RunnerRequest};
use skein_proto::wire::{FrameKind, encode_response};
use skein_proto::{Reply, Request};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

use crate::Client;
use crate::connect::DaemonInfo;
use crate::frame_io::{Frame, read_frame, write_frame};

/// The daemon's end of the connection.
pub struct Fake {
    r: ReadHalf<DuplexStream>,
    w: WriteHalf<DuplexStream>,
}

impl Fake {
    /// The next frame the client wrote.
    pub async fn read(&mut self) -> Frame {
        tokio::time::timeout(Duration::from_secs(5), read_frame(&mut self.r))
            .await
            .expect("client wrote nothing")
            .expect("frame")
    }

    pub async fn send(&mut self, kind: FrameKind, channel: u32, payload: &[u8]) {
        write_frame(&mut self.w, kind, channel, payload)
            .await
            .expect("write");
    }

    pub async fn respond_ok(&mut self, channel: u32, value: Value) {
        let (kind, payload) = encode_response(&Ok(Reply::Json(value)));
        self.send(kind, channel, &payload).await;
    }

    pub async fn respond_err(&mut self, channel: u32, message: &str) {
        let (kind, payload) = encode_response(&Err(message.to_string()));
        self.send(kind, channel, &payload).await;
    }
}

pub fn setup() -> (Client, Fake) {
    let (a, b) = tokio::io::duplex(1 << 16);
    let info = DaemonInfo {
        build: "test".into(),
        instance_id: "inst-1".into(),
        daemon_id: "daemon-1".into(),
        host_name: "host-1".into(),
        os: None,
    };
    let client = Client::from_stream(a, info);
    let (r, w) = tokio::io::split(b);
    (client, Fake { r, w })
}

pub fn stream_request() -> Request {
    Request::Runner(RunnerRequest::EnsureRunning {
        room_id: "r".into(),
        harness_id: "h".into(),
        rows: 24,
        cols: 80,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
    })
}

pub fn plain_request() -> Request {
    Request::Git(GitRequest::IsRepo { path: "p".into() })
}
