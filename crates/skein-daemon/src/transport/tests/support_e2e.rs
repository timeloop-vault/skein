//! Fixtures of the end-to-end tests (#796): the real dispatcher over a whole
//! daemon, a real shell PTY, the real socket server and the real client.
//! Nothing here is faked; every test owns its temp dir, room and endpoint.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use skein_client::{Client, StreamReceiver};
use skein_proto::request::{PtyRequest, RoomsRequest, RunnerRequest};
use skein_proto::room_commands::RoomCommand;
use skein_proto::room_mutations::RoomMutation;
use skein_proto::rooms::{Harness, Room};
use skein_proto::streams::PtyEvent;
use skein_proto::wire::{StreamItem, decode_pty_event};
use skein_proto::{Reply, Request};
use tempfile::TempDir;

use super::support::{Served, connect, serve_with, test_endpoint, within};
use crate::dispatch::Dispatcher;
use crate::dispatch::test_support::test_dispatcher;
use crate::pty::TerminalMode;
use crate::pty::engine::{AlacrittyEngine, TerminalEngine};
use crate::transport::InProcessLink;

pub const ROOM: &str = "r1";
pub const HARNESS: &str = "h1";

/// How long a wait on the shell or the daemon may take. Generous: the
/// pre-commit gate runs thousands of tests at once.
const LIMIT: Duration = Duration::from_secs(30);

#[cfg(windows)]
const SHELL: &str = "cmd.exe";
#[cfg(not(windows))]
const SHELL: &str = "sh";

/// A marker no other test (or an earlier run of this one) can print.
pub fn unique(tag: &str) -> String {
    static N: AtomicU32 = AtomicU32::new(0);
    format!(
        "{tag}{}x{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    )
}

/// `(typed, printed)`: running `typed` prints `printed`, and the typed text
/// (which the terminal echoes) does not contain it, so only an executed
/// command satisfies a wait on `printed`.
pub fn echo_pair(tag: &str) -> (String, String) {
    let tag = unique(tag);
    let (esc, plain) = if cfg!(windows) {
        ("mark^er", "marker")
    } else {
        ("mark''er", "marker")
    };
    (
        format!("echo sk796-{esc}-{tag}\r\n"),
        format!("sk796-{plain}-{tag}"),
    )
}

fn harness() -> Harness {
    serde_json::from_value(json!({
        "id": HARNESS, "kind": "byoh", "name": HARNESS, "status": "idle",
        "model": "", "tokens": "0", "cmd": [SHELL], "sessionId": null,
    }))
    .unwrap()
}

/// A room with the given harnesses.
pub fn room(id: &str, name: &str, cwd: &std::path::Path, harnesses: Vec<Harness>) -> Room {
    let active = harnesses.first().map(|h| h.id.clone()).unwrap_or_default();
    let mut v: Value = json!({
        "id": id, "name": name, "task": "", "status": "idle", "badge": 0,
        "activeHarnessId": active, "cwd": cwd.to_string_lossy(),
    });
    v["harnesses"] = serde_json::to_value(harnesses).unwrap();
    serde_json::from_value(v).unwrap()
}

/// The daemon and its socket. Dropping it stops every harness.
pub struct E2e {
    pub d: Arc<Dispatcher>,
    pub link: Arc<InProcessLink>,
    pub served: Served,
    pub work: PathBuf,
    _dir: TempDir,
}

impl E2e {
    /// A dispatcher in `mode`, its store loaded, and (with `shell`) room
    /// `r1` holding one shell harness `h1` that nothing has started yet.
    /// The server is given the dispatcher's own event sink.
    pub fn start(mode: TerminalMode, shell: bool) -> Self {
        let dir = TempDir::new().unwrap();
        let work = dir.path().join("work");
        std::fs::create_dir_all(&work).unwrap();
        // The mode is read once, at daemon build, on this thread.
        TerminalMode::force_on_this_thread(mode);
        let d = test_dispatcher(&dir.path().join("data"));
        TerminalMode::force_on_this_thread(TerminalMode::Raw);
        crate::rooms::load_rooms(&d.db, &d.rooms).unwrap();
        // Only the test starts harnesses (the worker would race it).
        d.harness_runner.pause_worker(true);
        if shell {
            let room = room(ROOM, ROOM, &work, vec![harness()]);
            let out = d
                .rooms
                .apply("e2e", vec![RoomMutation::CreateRoom { room }])
                .unwrap();
            assert!(out.skipped.is_empty(), "{:?}", out.skipped);
        }
        let link = Arc::new(InProcessLink::new(Arc::clone(&d)));
        let served = serve_with(test_endpoint(), link.clone(), d.event_seq.clone(), None);
        Self {
            d,
            link,
            served,
            work,
            _dir: dir,
        }
    }

    pub async fn client(&self) -> Client {
        connect(self.served.endpoint()).await
    }
}

impl Drop for E2e {
    fn drop(&mut self) {
        // The shells must not outlive the test.
        for room in self.d.rooms.rooms() {
            for h in &room.harnesses {
                self.d.harness_runner.stop_harness(&h.id);
            }
        }
    }
}

pub fn ensure(rows: u16, cols: u16) -> Request {
    Request::Runner(RunnerRequest::EnsureRunning {
        room_id: ROOM.into(),
        harness_id: HARNESS.into(),
        rows,
        cols,
        env_profile: None,
        expect_cmd: None,
        expect_launch: None,
        run_shell: None,
    })
}

pub fn pty_write(id: &str, attach_id: Option<u64>, data: &str) -> Request {
    Request::Pty(PtyRequest::Write {
        id: id.into(),
        data: data.into(),
        attach_id,
    })
}

pub fn pty_resize(id: &str, attach_id: Option<u64>, rows: u16, cols: u16) -> Request {
    Request::Pty(PtyRequest::Resize {
        id: id.into(),
        rows,
        cols,
        attach_id,
    })
}

pub fn detach(attach_id: Option<u64>) -> Request {
    Request::Runner(RunnerRequest::Detach {
        harness_id: HARNESS.into(),
        attach_id,
    })
}

/// An ordered (`RequestNow`) request, answered with its JSON.
pub async fn ordered(client: &Client, request: Request) -> Value {
    json_of(within("ordered request", client.request_ordered(request)).await)
}

/// A normal request, answered with its JSON.
pub async fn ask(client: &Client, request: Request) -> Value {
    json_of(within("request", client.request(request)).await)
}

fn json_of(response: skein_proto::Response) -> Value {
    match response {
        Ok(Reply::Json(v)) => v,
        other => panic!("expected a JSON reply, got {other:?}"),
    }
}

/// Rooms commands through the socket.
pub async fn execute(client: &Client, commands: Vec<RoomCommand>) -> Value {
    ask(
        client,
        Request::Rooms(RoomsRequest::Execute {
            client_id: "e2e".into(),
            commands,
        }),
    )
    .await
}

/// One attached view: the stream a `Runner(EnsureRunning)` opened, what it
/// delivered so far, and a terminal that follows it the way a view does.
pub struct Attached {
    pub rx: StreamReceiver,
    pub reply: Value,
    pub pty_id: String,
    pub attach_id: u64,
    /// Every output byte, in order.
    pub bytes: Vec<u8>,
    pub grids: Vec<(u16, u16)>,
    pub exits: Vec<Option<u32>>,
    /// How many output items arrived.
    pub data_items: usize,
    pub screen: AlacrittyEngine,
}

impl Attached {
    pub async fn open(client: &Client, rows: u16, cols: u16) -> Self {
        let (answer, rx) = client.request_stream(ensure(rows, cols), false).unwrap();
        let reply = json_of(within("ensure", answer).await);
        Self {
            rx,
            pty_id: reply["id"].as_str().expect("a pty id").to_owned(),
            attach_id: reply["attachId"].as_u64().expect("an attach id"),
            reply,
            bytes: Vec::new(),
            grids: Vec::new(),
            exits: Vec::new(),
            data_items: 0,
            screen: AlacrittyEngine::new(rows, cols),
        }
    }

    fn take(&mut self, item: StreamItem) {
        let is_bytes = matches!(item, StreamItem::Bytes(_));
        match decode_pty_event(item).expect("a decodable pty item") {
            PtyEvent::Data { chunk } => {
                assert!(is_bytes, "output arrived wrapped in JSON");
                self.data_items += 1;
                self.bytes.extend_from_slice(chunk.as_bytes());
                self.screen.feed(chunk.as_bytes());
            }
            PtyEvent::Grid { rows, cols } => {
                self.grids.push((rows, cols));
                self.screen.resize(rows, cols);
            }
            PtyEvent::Exit { code } => self.exits.push(code),
        }
    }

    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    pub fn screen_has(&self, needle: &str) -> bool {
        self.screen.screen_text().iter().any(|r| r.contains(needle))
    }

    /// Reads until `done` holds (checked before each read and after every
    /// item). Panics when the stream ends or `LIMIT` passes first.
    pub async fn read_until(&mut self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        let deadline = Instant::now() + LIMIT;
        while !done(self) {
            let left = deadline.saturating_duration_since(Instant::now());
            let item = tokio::time::timeout(left, self.rx.recv())
                .await
                .unwrap_or_else(|_| panic!("timed out waiting for {what}; got {:?}", self.text()));
            let item = item.unwrap_or_else(|| {
                panic!("stream ended waiting for {what}; got {:?}", self.text())
            });
            self.take(item);
        }
    }

    pub async fn wait_text(&mut self, needle: &str) {
        self.read_until(needle, |a| a.text().contains(needle)).await;
    }

    /// Reads until the screen shows `needle` (frames mode: the stream is VT
    /// redraws, so the screen, not the bytes, is what to look at).
    pub async fn wait_screen(&mut self, needle: &str) {
        self.read_until(needle, |a| a.screen_has(needle)).await;
    }

    /// Reads until the daemon ends the stream.
    pub async fn ended(&mut self) {
        let deadline = Instant::now() + LIMIT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let next = tokio::time::timeout(left, self.rx.recv()).await;
            let next =
                next.unwrap_or_else(|_| panic!("the stream did not end; got {:?}", self.text()));
            match next {
                Some(item) => self.take(item),
                None => return,
            }
        }
    }

    /// Types `data` as this view (ordered, the way sync commands go).
    pub async fn type_in(&self, client: &Client, data: &str) {
        let sent = ordered(client, pty_write(&self.pty_id, Some(self.attach_id), data)).await;
        assert_eq!(sent, Value::Null);
    }
}

/// Polls `cond` every few ms until it holds; panics after `LIMIT`.
pub async fn until(what: &str, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + LIMIT;
    while !cond() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}
