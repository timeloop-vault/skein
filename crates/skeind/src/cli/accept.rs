//! `skeind accept on|off|status` (#1208): sends the request and words the
//! answer. The wording is pure, over the daemon's replies.

use std::net::{IpAddr, SocketAddr};

use skein_client::Client;
use skein_proto::accept::{AcceptState, AcceptStatus};
use skein_proto::devices::{DeviceEntry, DeviceList};
use skein_proto::request::{AcceptRequest, DevicesRequest};
use skein_proto::{Reply, Request};

use super::{REQUEST_TIMEOUT, STDOUT_FAILED, err, json_of, out, refusal, unreadable};

/// What `accept` was asked to do.
#[derive(Debug, PartialEq, Eq)]
pub enum AcceptAction {
    Status,
    /// An absent field is left as it is; an empty `workspace_root` clears it.
    On {
        address: Option<String>,
        port: Option<u16>,
        workspace_root: Option<String>,
    },
    Off,
}

/// Runs `action` against the connected daemon.
pub(super) async fn run(client: &Client, action: AcceptAction) -> Result<(), String> {
    match action {
        AcceptAction::Status => show(&status(client, AcceptRequest::Status).await?),
        AcceptAction::On {
            address,
            port,
            workspace_root,
        } => {
            let set = AcceptRequest::Set {
                enabled: Some(true),
                address,
                port,
                workspace_root,
            };
            show(&status(client, set).await?)
        }
        AcceptAction::Off => off(client).await,
    }
}

async fn off(client: &Client) -> Result<(), String> {
    // Read first: afterwards nobody is connected. A failure here must not
    // keep the listener open.
    let devices = devices(client).await;
    let set = AcceptRequest::Set {
        enabled: Some(false),
        address: None,
        port: None,
        workspace_root: None,
    };
    let devices = devices.as_deref().ok();
    let reply = send_raw(client, Request::Accept(set))
        .await
        .map_err(|e| off_refusal(&e, devices))?;
    json_of(reply)?;
    out(&off_text(devices), STDOUT_FAILED)
}

async fn send(client: &Client, request: Request) -> Result<Reply, String> {
    send_raw(client, request).await.map_err(|e| refusal(&e))
}

/// [`send`] with a refusal left as the daemon sent it.
async fn send_raw(client: &Client, request: Request) -> Result<Reply, String> {
    tokio::time::timeout(REQUEST_TIMEOUT, client.request(request))
        .await
        .map_err(|_| "the daemon did not answer in time".to_owned())?
}

async fn status(client: &Client, request: AcceptRequest) -> Result<AcceptStatus, String> {
    let reply = send(client, Request::Accept(request)).await?;
    serde_json::from_value(json_of(reply)?).map_err(unreadable)
}

async fn devices(client: &Client) -> Result<Vec<DeviceEntry>, String> {
    let reply = send(client, Request::Devices(DevicesRequest::List)).await?;
    serde_json::from_value::<DeviceList>(json_of(reply)?)
        .map(|list| list.devices)
        .map_err(unreadable)
}

fn show(status: &AcceptStatus) -> Result<(), String> {
    out(&status_text(status), STDOUT_FAILED)?;
    if let Some(warning) = exposure_warning(status) {
        err(&warning);
    }
    Ok(())
}

/// `ip:port`, an IPv6 address in brackets.
fn endpoint(address: &str, port: u16) -> String {
    address.parse::<IpAddr>().map_or_else(
        |_| format!("{address}:{port}"),
        |ip| SocketAddr::new(ip, port).to_string(),
    )
}

/// The readout of `on` and `status`. No trailing newline.
fn status_text(s: &AcceptStatus) -> String {
    let wanted = s.address.as_deref().map(|a| endpoint(a, s.port));
    let state = match s.state {
        AcceptState::Off => match &wanted {
            Some(wanted) => format!("off (address {wanted})"),
            None => "off".to_owned(),
        },
        AcceptState::Listening => {
            let bound = s.listening.clone().or(wanted).unwrap_or_default();
            format!("on, listening on {bound}")
        }
        AcceptState::Retrying => format!(
            "on, waiting for {}: {}, retrying",
            wanted.as_deref().unwrap_or("an address"),
            s.error.as_deref().unwrap_or("not listening yet")
        ),
    };
    let mut lines = vec![format!("connections: {state}")];
    if s.set_by_start_command {
        lines.push("set by the start command (--listen)".to_owned());
    }
    let root = match &s.workspace_root {
        Some(root) if s.workspace_root_set_by_start_command => {
            format!("{root} (set by the start command, --workspace-root)")
        }
        Some(root) => root.clone(),
        None => "none; remote devices cannot create rooms without one".to_owned(),
    };
    lines.push(format!("workspace root: {root}"));
    lines.push(format!("connected devices: {}", s.connected_devices));
    if let Some(error) = &s.workspace_root_error {
        lines.push(format!("workspace root error: {error}"));
    }
    if let Some(code) = &s.unsupported {
        lines.push(super::refusal(code));
    }
    // While retrying it is already in the first line.
    if let Some(error) = &s.error
        && s.state != AcceptState::Retrying
    {
        lines.push(format!("error: {error}"));
    }
    lines.join("\n")
}

/// The line for stderr when the listener is on an unspecified address.
fn exposure_warning(s: &AcceptStatus) -> Option<String> {
    let address = s.address.as_deref()?;
    let ip = address.parse::<IpAddr>().ok()?.to_canonical();
    (s.state != AcceptState::Off && ip.is_unspecified())
        .then(|| format!("warning: {address} is reachable from every network this computer joins"))
}

/// What `off` prints. `devices` is the list from before the change, `None`
/// when it could not be read.
fn off_text(devices: Option<&[DeviceEntry]>) -> String {
    format!(
        "connections are off; pairings are kept\n{}",
        cut_off(devices)
    )
}

/// The line for stderr when `off` is refused. `save_failed` comes after the
/// daemon has closed the listener, while the file may still say on.
fn off_refusal(e: &str, devices: Option<&[DeviceEntry]>) -> String {
    let Some(why) = e.strip_prefix("save_failed:") else {
        return refusal(e);
    };
    format!(
        "connections are closed now, but the change could not be saved: {}\n\
         skeind may accept connections again at its next start, if the stored \
         setting is still on, unless `skeind accept off` succeeds\n{}",
        why.trim(),
        cut_off(devices)
    )
}

/// Which paired devices the change disconnected.
fn cut_off(devices: Option<&[DeviceEntry]>) -> String {
    let connected = devices.map(|all| {
        all.iter()
            .filter(|d| d.connections > 0)
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>()
    });
    match connected {
        None => "which devices were connected could not be read".to_owned(),
        Some(names) if names.is_empty() => "no paired device was connected".to_owned(),
        Some(names) => format!("disconnected: {}", names.join(", ")),
    }
}

#[cfg(test)]
#[path = "accept_tests.rs"]
mod tests;
