//! The host commands `skeind pair` and `skeind devices` (#977): a `cli`
//! client of the running daemon over its local socket. They take no instance
//! lock, set up no logging and build no daemon: connect, send one request,
//! print, exit. The pairing string is a secret and goes to stdout only.

mod parse;
mod render;
mod stdout_check;

use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use skein_client::Client;
use skein_proto::devices::{DeviceList, PairingOpened};
use skein_proto::request::DevicesRequest;
use skein_proto::wire::{ClientKind, Endpoint, Hello};
use skein_proto::{Reply, Request};

pub use parse::{is_subcommand, parse};

const PAIRING_NOT_WRITTEN: &str =
    "could not write the pairing string to stdout; run skeind pair again";
const STDOUT_FAILED: &str = "could not write the result to stdout";
const STDOUT_UNUSABLE: &str = "stdout is closed or discards output, so the pairing string could not be shown; run skeind pair with stdout on a terminal, a pipe or a file";

/// How long one request may wait for the daemon's answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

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

/// Runs the command.
///
/// # Errors
/// One line for stderr: the failed connect, a refusal or an unreadable reply.
pub async fn run(inv: Invocation) -> Result<(), String> {
    let Invocation { conn, action } = inv;
    // Before anything is opened in the daemon: a pairing nobody can read would
    // only void the earlier one.
    if matches!(action, Action::Pair { .. }) && !stdout_check::stdout_usable() {
        return Err(STDOUT_UNUSABLE.to_owned());
    }
    let endpoint = Endpoint::for_profile(&conn.identifier, &conn.data_dir);
    let client = Client::connect(&endpoint, Hello::new(ClientKind::Cli, vec![]))
        .await
        .map_err(|e| render::connect_error_message(&e, &conn.identifier, &conn.data_dir))?;
    let (request, kind) = match action {
        Action::Pair {
            name,
            expires_in_secs,
        } => (
            DevicesRequest::OpenPairing {
                name,
                expires_in_secs,
            },
            Kind::Pair,
        ),
        Action::List => (DevicesRequest::List, Kind::List),
        Action::Revoke { device_id } => (
            DevicesRequest::Revoke {
                device_id: device_id.clone(),
            },
            Kind::Revoke(device_id),
        ),
    };
    let reply = tokio::time::timeout(REQUEST_TIMEOUT, client.request(Request::Devices(request)))
        .await
        .map_err(|_| "the daemon did not answer in time".to_owned())?
        .map_err(|e| render::refusal_message(&e))?;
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
        Kind::Pair => {
            let opened =
                serde_json::from_value::<PairingOpened>(json_of(reply)?).map_err(unreadable)?;
            out(&opened.pairing, PAIRING_NOT_WRITTEN)?;
            err(&render::pair_note(&opened.key_hash));
        }
    }
    Ok(())
}

/// What the reply is to be read as.
enum Kind {
    Pair,
    List,
    Revoke(String),
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
