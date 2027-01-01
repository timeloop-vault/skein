//! The host commands `skeind pair`, `skeind devices` (#977), `skeind peers` (#1108),
//! `skeind accept` (#1208) and `skeind update` (#994): a `cli`
//! client of the running daemon over its local socket. They take no instance
//! lock, set up no logging and build no daemon: connect, send one request,
//! print, exit. The pairing string is a secret and goes to stdout only.

mod accept;
mod parse;
mod render;
mod stdout_check;

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use skein_client::Client;
use skein_proto::accept::AcceptStatus;
use skein_proto::devices::{DeviceList, PairingOpened};
use skein_proto::peers::PeerList;
use skein_proto::request::{AcceptRequest, DevicesRequest, PeersRequest};
use skein_proto::wire::{ClientKind, Endpoint, Hello};
use skein_proto::{Reply, Request};

pub use accept::AcceptAction;
pub use parse::{is_subcommand, parse};

const PAIRING_NOT_WRITTEN: &str =
    "could not write the pairing string to stdout; run skeind pair again";
const STDOUT_FAILED: &str = "could not write the result to stdout";
const STDOUT_UNUSABLE: &str = "stdout is closed or discards output, so the pairing string could not be shown; run skeind pair with stdout on a terminal, a pipe or a file";

/// How long one request may wait for the daemon's answer.
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// The connected client, or the one line for a failed connect.
pub(crate) async fn connect(conn: &Conn) -> Result<Client, String> {
    connect_typed(conn)
        .await
        .map_err(|e| connect_message(&e, conn))
}

/// The connected client, or the typed error, for a caller that tells the
/// failures apart.
pub(crate) async fn connect_typed(conn: &Conn) -> Result<Client, skein_client::ConnectError> {
    let endpoint = Endpoint::for_profile(&conn.identifier, &conn.data_dir);
    Client::connect(&endpoint, Hello::new(ClientKind::Cli, vec![])).await
}

/// The one line for a failed connect.
pub(crate) fn connect_message(e: &skein_client::ConnectError, conn: &Conn) -> String {
    render::connect_error_message(e, &conn.identifier, &conn.data_dir)
}

/// A refusal as the one line for stderr.
pub(crate) fn refusal(e: &str) -> String {
    render::refusal_message(e)
}

/// Which daemon to talk to.
#[derive(Debug, PartialEq, Eq)]
pub struct Conn {
    pub identifier: String,
    pub data_dir: PathBuf,
}

/// What to ask of it.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Pair {
        name: Option<String>,
        expires_in_secs: Option<u64>,
    },
    List,
    Revoke {
        device_id: String,
    },
    /// `skeind peers` (#1108).
    Peers,
    /// `skeind peers rooms <daemonId> on|off`.
    PeersRooms {
        daemon_id: String,
        allowed: bool,
    },
    /// `skeind peers revoke <daemonId>`: every credential of that peer.
    PeersRevoke {
        daemon_id: String,
    },
    /// `skeind accept on|off|status` (#1208).
    Accept(AcceptAction),
    /// `skeind update [--version X]` (#994).
    Update {
        version: Option<String>,
    },
}

/// A parsed host command.
#[derive(Debug, PartialEq, Eq)]
pub struct Invocation {
    pub conn: Conn,
    pub action: Action,
}

/// Writes `line` and a newline to `w`, then flushes it; any failure (a closed
/// pipe, a short write) is the error. The text is never part of it.
fn write_line(w: &mut impl Write, line: &str) -> std::io::Result<()> {
    writeln!(w, "{line}")?;
    w.flush()
}

/// `line` to stdout, or `failure` (which must not contain the line) when that
/// does not work.
fn out(line: &str, failure: &str) -> Result<(), String> {
    write_line(&mut std::io::stdout().lock(), line).map_err(|_| failure.to_owned())
}

fn err(line: &str) {
    let _ = writeln!(std::io::stderr(), "{line}");
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The JSON of a reply, to be decoded by the caller with [`unreadable`] as
/// the error: it never carries the payload, which may be the pairing secret.
fn json_of(reply: Reply) -> Result<serde_json::Value, String> {
    match reply {
        Reply::Json(value) => Ok(value),
        Reply::Bytes(_) => Err("unexpected reply from the daemon".to_owned()),
    }
}

fn unreadable<E>(_: E) -> String {
    "unreadable reply from the daemon".to_owned()
}

/// Exit status when `skeind update` installed the new version but no daemon
/// came back to run it (no service manager, or a crash loop). Every other
/// failure exits 1.
pub const EXIT_NOT_RUNNING: u8 = 3;

/// Why a host command failed: the one line for stderr, and the exit status.
#[derive(Debug, PartialEq, Eq)]
pub enum CliError {
    /// An ordinary failure: exit status 1.
    Message(String),
    /// Installed, but no daemon came back: [`EXIT_NOT_RUNNING`].
    NotRunning(String),
}

impl CliError {
    /// The line for stderr.
    pub fn message(&self) -> &str {
        match self {
            Self::Message(m) | Self::NotRunning(m) => m,
        }
    }

    /// The process exit status.
    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Message(_) => 1,
            Self::NotRunning(_) => EXIT_NOT_RUNNING,
        }
    }
}

impl From<String> for CliError {
    fn from(m: String) -> Self {
        Self::Message(m)
    }
}

/// The exit status of a finished host command: 0 on success.
pub fn exit_status(result: &Result<(), CliError>) -> u8 {
    result.as_ref().map_or_else(CliError::exit_code, |()| 0)
}

/// Runs the command.
///
/// # Errors
/// One line for stderr: the failed connect, a refusal or an unreadable reply.
pub async fn run(inv: Invocation) -> Result<(), CliError> {
    let Invocation { conn, action } = inv;
    // Before anything is opened in the daemon: a pairing nobody can read would
    // only void the earlier one.
    if matches!(action, Action::Pair { .. }) && !stdout_check::stdout_usable() {
        return Err(STDOUT_UNUSABLE.to_owned().into());
    }
    if let Action::Update { version } = action {
        return crate::update::run(&conn, version, |n| std::env::var(n).ok()).await;
    }
    let client = connect(&conn).await?;
    let (request, kind) = match action {
        Action::Pair {
            name,
            expires_in_secs,
        } => (
            Request::Devices(DevicesRequest::OpenPairing {
                name,
                expires_in_secs,
            }),
            Kind::Pair,
        ),
        // Handled above, before connecting.
        Action::Update { .. } => return Ok(()),
        Action::Accept(action) => return Ok(accept::run(&client, action).await?),
        Action::List => (Request::Devices(DevicesRequest::List), Kind::List),
        Action::Revoke { device_id } => (
            Request::Devices(DevicesRequest::Revoke {
                device_id: device_id.clone(),
            }),
            Kind::Revoke(device_id),
        ),
        Action::Peers => (Request::Peers(PeersRequest::List), Kind::Peers),
        Action::PeersRooms { daemon_id, allowed } => (
            Request::Peers(PeersRequest::SetRooms {
                daemon_id: daemon_id.clone(),
                allowed,
            }),
            Kind::PeersRooms(daemon_id, allowed),
        ),
        Action::PeersRevoke { daemon_id } => (
            Request::Peers(PeersRequest::Revoke {
                daemon_id: daemon_id.clone(),
                credential_id: None,
            }),
            Kind::Revoke(daemon_id),
        ),
    };
    Ok(send_command(&client, request, kind).await?)
}

async fn send_command(client: &Client, request: Request, kind: Kind) -> Result<(), String> {
    let refusal = if matches!(request, Request::Peers(PeersRequest::Revoke { .. })) {
        render::peer_revoke_refusal_message
    } else {
        render::refusal_message
    };
    let reply = tokio::time::timeout(REQUEST_TIMEOUT, client.request(request))
        .await
        .map_err(|_| "the daemon did not answer in time".to_owned())?;
    let reply = match reply {
        Ok(reply) => reply,
        Err(e) if matches!(kind, Kind::Pair) && e == "not_listening" => {
            return Err(refused_start(client).await.unwrap_or_else(|| refusal(&e)));
        }
        Err(e) => return Err(refusal(&e)),
    };
    match kind {
        Kind::Revoke(id) => out(&format!("revoked {id}"), STDOUT_FAILED)?,
        Kind::List => out(
            &render::devices_table(
                &serde_json::from_value::<DeviceList>(json_of(reply)?)
                    .map_err(unreadable)?
                    .devices,
                now_ms(),
            ),
            STDOUT_FAILED,
        )?,
        Kind::Peers => out(
            &render::peers_table(
                &serde_json::from_value::<PeerList>(json_of(reply)?)
                    .map_err(unreadable)?
                    .peers,
            ),
            STDOUT_FAILED,
        )?,
        Kind::PeersRooms(id, allowed) => {
            out(&render::rooms_set(&id, allowed), STDOUT_FAILED)?;
        }
        Kind::Pair => {
            let opened =
                serde_json::from_value::<PairingOpened>(json_of(reply)?).map_err(unreadable)?;
            out(&opened.pairing, PAIRING_NOT_WRITTEN)?;
            err(&render::pair_note(&opened.key_hash));
        }
    }
    Ok(())
}

/// [`render::pair_refused_start_message`] of the daemon's status; `None` too
/// when that cannot be read.
async fn refused_start(client: &Client) -> Option<String> {
    let request = Request::Accept(AcceptRequest::Status);
    let reply = tokio::time::timeout(REQUEST_TIMEOUT, client.request(request))
        .await
        .ok()?
        .ok()?;
    let status = serde_json::from_value::<AcceptStatus>(json_of(reply).ok()?).ok()?;
    render::pair_refused_start_message(&status)
}

/// What the reply is to be read as.
enum Kind {
    Pair,
    List,
    /// A revoked device or peer, by its id.
    Revoke(String),
    Peers,
    PeersRooms(String, bool),
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
