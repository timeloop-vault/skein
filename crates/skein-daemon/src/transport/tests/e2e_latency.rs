//! Keystroke echo latency (#796), measured by hand:
//!
//!     cargo test -p skein-daemon keystroke_echo_latency -- --ignored --nocapture
//!
//! One shell PTY, two ways to type into it and read the echo: in process
//! (`InProcessLink::request_now` and a channel-backed PTY sink, what the app
//! did before the socket) and over the socket (`request_ordered` and the
//! client's stream receiver). The numbers are printed, never asserted.

use std::time::{Duration, Instant};

use skein_client::{Client, StreamReceiver};
use skein_proto::streams::PtyEvent;
use skein_proto::wire::StreamItem;
use tokio::sync::mpsc;

use super::support_e2e::{Attached, E2e, ensure, pty_write};
use crate::dispatch::ClientStream;
use crate::pty::TerminalMode;
use crate::stream_sink::StreamSink;
use crate::transport::{DaemonLink, InProcessLink};

const WARM_UP: usize = 20;
const SAMPLES: usize = 300;
/// Typed one at a time, so an echo is told from its neighbours: none of
/// them is in a prompt or a path, and consecutive ones differ.
const KEYS: [char; 8] = ['#', '@', '~', '!', '$', ';', '+', '='];
/// Erases the typed character again (`DEL` is backspace to both shells).
const ERASE: &str = "\x7f";

struct ChanSink(mpsc::UnboundedSender<PtyEvent>);

impl StreamSink<PtyEvent> for ChanSink {
    fn send(&self, event: PtyEvent) -> Result<(), String> {
        self.0.send(event).map_err(|e| e.to_string())
    }
}

/// One way of typing into the shell and reading what it prints.
trait Echo {
    /// Queues `data` as input; does not wait for it to be accepted.
    fn send(&mut self, data: &str);
    /// The next chunk of output, `None` after `limit` of silence.
    async fn recv(&mut self, limit: Duration) -> Option<String>;
}

struct InProcess {
    link: std::sync::Arc<InProcessLink>,
    pty_id: String,
    rx: mpsc::UnboundedReceiver<PtyEvent>,
}

impl Echo for InProcess {
    fn send(&mut self, data: &str) {
        let done = self
            .link
            .request_now(pty_write(&self.pty_id, None, data), None);
        assert!(done.is_ok(), "{done:?}");
    }

    async fn recv(&mut self, limit: Duration) -> Option<String> {
        loop {
            match tokio::time::timeout(limit, self.rx.recv()).await.ok()? {
                Some(PtyEvent::Data { chunk }) => return Some(chunk),
                Some(_) => {}
                None => panic!("the in-process sink was dropped"),
            }
        }
    }
}

struct OverSocket {
    client: Client,
    pty_id: String,
    rx: StreamReceiver,
}

impl Echo for OverSocket {
    fn send(&mut self, data: &str) {
        // The answer is read by a task, so it is not on the timed path.
        tokio::spawn(
            self.client
                .request_ordered(pty_write(&self.pty_id, None, data)),
        );
    }

    async fn recv(&mut self, limit: Duration) -> Option<String> {
        loop {
            match tokio::time::timeout(limit, self.rx.recv()).await.ok()? {
                Some(StreamItem::Bytes(b)) => {
                    return Some(String::from_utf8_lossy(&b).into_owned());
                }
                Some(StreamItem::Json(_)) => {}
                None => panic!("the stream ended"),
            }
        }
    }
}

/// Reads until the shell has been quiet for a moment.
async fn settle(path: &mut impl Echo) {
    for _ in 0..200 {
        if path.recv(Duration::from_millis(40)).await.is_none() {
            return;
        }
    }
    panic!("the shell never went quiet");
}

/// Microseconds from sending a key to its echo arriving, per sample.
async fn measure(path: &mut impl Echo) -> Vec<u128> {
    settle(path).await;
    let mut micros = Vec::new();
    for i in 0..WARM_UP + SAMPLES {
        let key = KEYS[i % KEYS.len()];
        let sent = Instant::now();
        path.send(&key.to_string());
        loop {
            let chunk = path
                .recv(Duration::from_secs(20))
                .await
                .expect("the echo never came");
            if chunk.contains(key) {
                break;
            }
        }
        let took = sent.elapsed();
        if i >= WARM_UP {
            micros.push(took.as_micros());
        }
        path.send(ERASE);
        settle(path).await;
    }
    micros
}

struct Stats {
    min: u128,
    p50: u128,
    p95: u128,
    max: u128,
}

fn stats(mut v: Vec<u128>) -> Stats {
    v.sort_unstable();
    let n = v.len();
    Stats {
        min: v[0],
        p50: v[n / 2],
        p95: v[(n * 95).div_ceil(100) - 1],
        max: v[n - 1],
    }
}

fn row(name: &str, s: &Stats) {
    println!(
        "{name:<11} {SAMPLES:>4} {:>8} {:>8} {:>8} {:>8}",
        s.min, s.p50, s.p95, s.max
    );
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "measurement, run by hand"]
async fn keystroke_echo_latency() {
    let e = E2e::start(TerminalMode::Raw, true);

    // In process: ensure with a channel-backed sink.
    let (tx, rx) = mpsc::unbounded_channel();
    let reply = e
        .link
        .request(
            ensure(24, 80),
            Some(ClientStream::Pty(Box::new(ChanSink(tx)))),
        )
        .await
        .expect("ensure in process");
    let skein_proto::Reply::Json(reply) = reply else {
        panic!("bytes reply")
    };
    let pty_id = reply["id"].as_str().unwrap().to_owned();
    let mut in_process = InProcess {
        link: e.link.clone(),
        pty_id: pty_id.clone(),
        rx,
    };
    let local = stats(measure(&mut in_process).await);
    drop(in_process);

    // Over the socket: a new view of the same PTY replaces the sink.
    let client = e.client().await;
    let view = Attached::open(&client, 24, 80).await;
    assert_eq!(view.pty_id, pty_id, "the same shell");
    let mut over_socket = OverSocket {
        client: client.clone(),
        pty_id,
        rx: view.rx,
    };
    let remote = stats(measure(&mut over_socket).await);

    println!();
    println!("keystroke echo, microseconds ({WARM_UP} warm-up samples dropped)");
    println!(
        "{:<11} {:>4} {:>8} {:>8} {:>8} {:>8}",
        "path", "n", "min", "p50", "p95", "max"
    );
    row("in-process", &local);
    row("socket", &remote);
    let diff = i128::try_from(remote.p50).unwrap() - i128::try_from(local.p50).unwrap();
    println!("p50 difference (socket - in-process): {diff} us");
}
