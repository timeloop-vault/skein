//! The socket side of the tray helper: connect to `skeind`, poll its status,
//! accept state and paired devices (see [`crate::notices`]) and relay a stop request. No GUI; the shell turns [`Update`]s into menu
//! state and sends [`Command`]s.

use std::time::Duration;

use skein_client::{Client, ConnectError};
use skein_proto::accept::AcceptStatus;
use skein_proto::devices::DeviceList;
use skein_proto::lifecycle::DaemonStatus;
use skein_proto::request::{AcceptRequest, DaemonRequest, DevicesRequest};
use skein_proto::wire::{ClientKind, Endpoint, Hello};
use skein_proto::{Reply, Request, RunningHarness};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::notices::{Notice, Watch};

/// How often the binary asks the daemon for its status.
pub const POLL: Duration = Duration::from_secs(3);

/// How long one request may wait for the daemon's answer.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// The text the client gives a request that the dropped link left unanswered.
const CLOSED: &str = "daemon connection closed";

/// What the session tells the shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// The harnesses the daemon reports running.
    Status(Vec<RunningHarness>),
    /// Whether the daemon accepts connections, read after each polled status;
    /// `None` when either read got no usable answer.
    Accept(Option<AcceptStatus>),
    /// An OS notification the tray has to send.
    Notify(Notice),
    /// A one-line problem for the menu, such as a refused stop.
    Notice(String),
    /// The connection is gone. Always the last update, sent once.
    Closed,
}

/// What the shell asks the session to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Stop,
}

/// Connects as a tray client, which declares no capabilities.
///
/// # Errors
/// The [`ConnectError`] of the connect, such as `NotRunning`.
pub async fn connect(endpoint: &Endpoint) -> Result<Client, ConnectError> {
    Client::connect(endpoint, Hello::new(ClientKind::Tray, vec![])).await
}

/// Decodes the reply of a `Status` or `Stop` request into its harness list.
fn running_of(reply: Reply) -> Result<Vec<RunningHarness>, String> {
    let Reply::Json(value) = reply else {
        return Err("unexpected reply to a daemon request".to_owned());
    };
    serde_json::from_value::<DaemonStatus>(value)
        .map(|status| status.running)
        .map_err(|e| format!("unreadable daemon status: {e}"))
}

/// The outcome of one status read.
#[derive(Debug, PartialEq, Eq)]
enum StatusRead {
    Running(Vec<RunningHarness>),
    /// Failed or closed (already logged, or reported by the `closed` branch).
    Failed,
    /// The daemon did not answer within the timeout.
    TimedOut,
}

/// Reads the status now. A request pending when the link drops fails with
/// [`CLOSED`] (the client fails every pending request), so a close is noticed
/// while waiting; the timeout covers a daemon that is up but silent.
async fn read_status(client: &Client, timeout: Duration) -> StatusRead {
    let request = client.request(Request::Daemon(DaemonRequest::Status));
    match tokio::time::timeout(timeout, request).await {
        Err(_) => {
            tracing::warn!("daemon status did not answer within {timeout:?}");
            StatusRead::TimedOut
        }
        Ok(reply) => match reply.and_then(running_of) {
            Ok(running) => StatusRead::Running(running),
            Err(e) if e == CLOSED => StatusRead::Failed,
            Err(e) => {
                tracing::warn!("daemon status failed: {e}");
                StatusRead::Failed
            }
        },
    }
}

/// Decodes the reply of an accept `Status` request.
fn accept_of(reply: Reply) -> Result<AcceptStatus, String> {
    let Reply::Json(value) = reply else {
        return Err("unexpected reply to an accept request".to_owned());
    };
    serde_json::from_value(value).map_err(|e| format!("unreadable accept status: {e}"))
}

/// Reads the accept status now. Only the first failure of a run of them is a
/// warning (`failing`), so the poll does not fill the log.
async fn read_accept(
    client: &Client,
    timeout: Duration,
    failing: &mut bool,
) -> Option<AcceptStatus> {
    let request = client.request(Request::Accept(AcceptRequest::Status));
    let read = match tokio::time::timeout(timeout, request).await {
        Err(_) => Err(format!("no answer within {timeout:?}")),
        Ok(reply) => reply.and_then(accept_of),
    };
    match read {
        Ok(accept) => {
            *failing = false;
            Some(accept)
        }
        Err(e) => {
            if e != CLOSED {
                if *failing {
                    tracing::debug!("accept status failed: {e}");
                } else {
                    tracing::warn!("accept status failed: {e}");
                    *failing = true;
                }
            }
            None
        }
    }
}

/// Reads the paired devices now. Like [`read_accept`], only the first failure
/// of a run of them is a warning.
async fn read_devices(
    client: &Client,
    timeout: Duration,
    failing: &mut bool,
) -> Option<DeviceList> {
    let request = client.request(Request::Devices(DevicesRequest::List));
    let read = match tokio::time::timeout(timeout, request).await {
        Err(_) => Err(format!("no answer within {timeout:?}")),
        Ok(reply) => reply.and_then(devices_of),
    };
    match read {
        Ok(devices) => {
            *failing = false;
            Some(devices)
        }
        Err(e) => {
            if e != CLOSED {
                if *failing {
                    tracing::debug!("device list failed: {e}");
                } else {
                    tracing::warn!("device list failed: {e}");
                    *failing = true;
                }
            }
            None
        }
    }
}

/// Decodes the reply of a devices `List` request.
fn devices_of(reply: Reply) -> Result<DeviceList, String> {
    let Reply::Json(value) = reply else {
        return Err("unexpected reply to a devices request".to_owned());
    };
    serde_json::from_value(value).map_err(|e| format!("unreadable device list: {e}"))
}

/// Sends the stop request and reports what came back.
async fn stop(client: &Client, timeout: Duration, on_update: &mut impl FnMut(Update)) {
    let request = client.request(Request::Daemon(DaemonRequest::Stop));
    match tokio::time::timeout(timeout, request).await {
        Err(_) => {
            tracing::warn!("daemon stop did not answer within {timeout:?}");
            on_update(Update::Notice(
                "Stop sent, but the daemon did not answer".to_owned(),
            ));
        }
        Ok(reply) => match reply.and_then(running_of) {
            Ok(running) => {
                let names: Vec<&str> = running.iter().map(|h| h.harness_name.as_str()).collect();
                tracing::info!("stopping the daemon, ending harnesses: {names:?}");
                on_update(Update::Status(running));
            }
            Err(e) if e == CLOSED => {}
            Err(e) => on_update(Update::Notice(format!("Stop refused: {e}"))),
        },
    }
}

/// Polls the status every `poll` (and once at once) and runs `commands`
/// until the connection closes or the command sender is dropped, then sends
/// [`Update::Closed`] and returns.
pub async fn run(
    client: Client,
    poll: Duration,
    commands: UnboundedReceiver<Command>,
    on_update: impl FnMut(Update) + Send,
) {
    run_with_timeout(client, poll, REQUEST_TIMEOUT, commands, on_update).await;
}

async fn run_with_timeout(
    client: Client,
    poll: Duration,
    timeout: Duration,
    mut commands: UnboundedReceiver<Command>,
    mut on_update: impl FnMut(Update) + Send,
) {
    tracing::info!(
        "connected to skeind {} (instance {})",
        client.build(),
        client.instance_id()
    );
    let closed = client.closed();
    tokio::pin!(closed);
    let mut ticker = tokio::time::interval(poll);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // Whether the unresponsive notice is already out, so it is sent once.
    let mut unresponsive = false;
    let mut accept_failing = false;
    let mut devices_failing = false;
    let mut watch = Watch::default();
    let reason = loop {
        tokio::select! {
            () = &mut closed => break "the daemon socket closed",
            command = commands.recv() => match command {
                Some(Command::Stop) => stop(&client, timeout, &mut on_update).await,
                None => break "the command sender was dropped",
            },
            _ = ticker.tick() => match read_status(&client, timeout).await {
                StatusRead::Running(running) => {
                    unresponsive = false;
                    on_update(Update::Status(running));
                    let accept = read_accept(&client, timeout, &mut accept_failing).await;
                    on_update(Update::Accept(accept.clone()));
                    if let Some(accept) = accept {
                        let devices = if watch.wants_devices(&accept) {
                            read_devices(&client, timeout, &mut devices_failing).await
                        } else {
                            None
                        };
                        for notice in watch.observe(&accept, devices.as_ref()) {
                            on_update(Update::Notify(notice));
                        }
                    }
                }
                StatusRead::TimedOut => {
                    on_update(Update::Accept(None));
                    if !unresponsive {
                        unresponsive = true;
                        on_update(Update::Notice("The Skein daemon is not answering".to_owned()));
                    }
                }
                StatusRead::Failed => on_update(Update::Accept(None)),
            }
        }
    };
    tracing::info!("session ended: {reason}");
    on_update(Update::Closed);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_status_reply_decodes_to_its_harnesses() {
        let reply = Reply::Json(json!({
            "pid": 7,
            "running": [{
                "harnessId": "h1", "roomId": "r1", "roomName": "Room",
                "harnessName": "Shell", "kind": "byoh",
            }],
        }));
        let running = running_of(reply).unwrap();
        assert_eq!(running.len(), 1);
        assert_eq!(running[0].harness_name, "Shell");
    }

    #[test]
    fn an_accept_reply_decodes_and_anything_else_is_an_error() {
        let reply = Reply::Json(json!({
            "enabled": false, "port": 7443, "state": "off",
            "setByStartCommand": false, "workspaceRootSetByStartCommand": false,
            "connectedDevices": 0,
        }));
        assert_eq!(accept_of(reply).unwrap().port, 7443);
        assert!(accept_of(Reply::Json(json!({"nope": 1}))).is_err());
    }

    #[test]
    fn a_reply_that_is_not_a_status_is_an_error() {
        assert!(running_of(Reply::Json(json!({"nope": 1}))).is_err());
        assert!(running_of(Reply::Json(json!(null))).is_err());
    }
}
