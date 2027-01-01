//! What the accept tests share: a daemon's profile, its CLI, and a device
//! paired with it over the network.

use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use skein_client::{Client, ConnectError};
use skein_proto::accept::{AcceptState, AcceptStatus};
use skein_proto::devices::parse_pairing_string;
use skein_proto::request::{AcceptRequest, DaemonRequest};
use skein_proto::wire::{Endpoint, RemoteEndpoint};
use skein_proto::{Reply, Request};
use tempfile::TempDir;

use crate::common::{Daemon, READY_LIMIT, STEP, connect_when_ready, hello, identifier};

/// One profile on a throwaway data dir.
pub struct Host {
    pub data: TempDir,
    pub id: String,
}

impl Host {
    pub fn new(test: &str) -> Self {
        Self {
            data: TempDir::new().unwrap(),
            id: identifier(test),
        }
    }

    /// Starts skeind on the profile and connects over the local socket.
    pub async fn start_with(&mut self, extra: &[&str]) -> (Client, Daemon) {
        let endpoint = Endpoint::for_profile(&self.id, self.data.path());
        let mut daemon = Daemon::start_with(&self.id, self.data.path(), extra);
        let client = connect_when_ready(&endpoint, &mut daemon).await;
        (client, daemon)
    }

    /// Runs a `skeind` host command against the profile.
    pub fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_skeind"))
            .env_remove("SKEIND_IDENTIFIER")
            .env_remove("SKEIND_DATA_DIR")
            .args(args)
            .arg("--identifier")
            .arg(&self.id)
            .arg("--data-dir")
            .arg(self.data.path())
            .output()
            .expect("run skeind")
    }

    /// [`Self::cli`] that must succeed; returns its stdout.
    pub fn cli_ok(&self, args: &[&str]) -> String {
        let out = self.cli(args);
        assert!(out.status.success(), "{args:?}: {}", stderr(&out));
        stdout(&out)
    }

    /// `skeind accept on` for 127.0.0.1 and `port`.
    pub fn accept_on(&self, port: u16) -> String {
        let port = port.to_string();
        self.cli_ok(&["accept", "on", "--address", "127.0.0.1", "--port", &port])
    }

    #[cfg_attr(not(windows), allow(dead_code))] // only the Windows tests
    pub fn path(&self) -> &Path {
        self.data.path()
    }
}

pub fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

pub fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A port nothing holds right now.
pub fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

/// Whether a TCP connection to `addr` is taken.
pub async fn connects(addr: &str) -> bool {
    tokio::time::timeout(STEP, tokio::net::TcpStream::connect(addr))
        .await
        .expect("tcp connect timed out")
        .is_ok()
}

pub async fn request(client: &Client, request: Request) -> Result<serde_json::Value, String> {
    let answer = tokio::time::timeout(STEP, client.request(request))
        .await
        .expect("request timed out")?;
    let Reply::Json(value) = answer else {
        panic!("bytes reply");
    };
    Ok(value)
}

/// A round trip that any device may make.
pub async fn ping(client: &Client) {
    request(client, Request::Daemon(DaemonRequest::Status))
        .await
        .expect("daemon status");
}

pub async fn status(client: &Client) -> AcceptStatus {
    let value = request(client, Request::Accept(AcceptRequest::Status))
        .await
        .expect("accept.status");
    serde_json::from_value(value).expect("an AcceptStatus")
}

/// Waits for the listener, which a start opens after the local socket.
pub async fn wait_listening(client: &Client) -> AcceptStatus {
    let deadline = Instant::now() + READY_LIMIT;
    loop {
        let now = status(client).await;
        if now.state == AcceptState::Listening {
            return now;
        }
        assert!(Instant::now() < deadline, "never listening: {now:?}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// A paired device: its id and what it dials with.
pub struct Device {
    pub id: String,
    pub remote: RemoteEndpoint,
}

impl Device {
    pub async fn connect(&self) -> Result<Client, ConnectError> {
        let endpoint = Endpoint::Remote(self.remote.clone());
        tokio::time::timeout(STEP, Client::connect(&endpoint, hello()))
            .await
            .expect("remote connect timed out")
    }

    /// The same device dialing another port.
    pub fn at(&self, addr: &str) -> Self {
        Self {
            id: self.id.clone(),
            remote: RemoteEndpoint {
                addr: addr.to_owned(),
                ..self.remote.clone()
            },
        }
    }
}

/// `skeind pair`, redeemed at `addr` as a device would.
pub async fn paired_device(host: &Host, addr: &str, name: &str) -> Device {
    let out = host.cli(&["pair"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let pairing = parse_pairing_string(stdout(&out).trim()).expect("a pairing string");
    let paired = tokio::time::timeout(
        READY_LIMIT,
        skein_client::pair(addr, &pairing.key_hash, &pairing.code, Some(name)),
    )
    .await
    .expect("pair timed out")
    .expect("pair");
    Device {
        id: paired.device_id,
        remote: RemoteEndpoint {
            addr: addr.to_owned(),
            key_hash: pairing.key_hash,
            token: paired.token,
        },
    }
}
