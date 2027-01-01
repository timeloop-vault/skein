//! Everything the host commands print, as pure functions over data: no IO,
//! no clock (the caller passes `now_ms`), so each is unit-testable.

use std::path::Path;

use skein_client::ConnectError;
use skein_proto::accept::AcceptStatus;
use skein_proto::devices::DeviceEntry;
use skein_proto::peers::{PeerDirection, PeerEntry, PeerLinkState};
use skein_proto::wire::ClientKind;

/// Epoch ms as UTC `YYYY-MM-DD HH:MM`.
pub fn format_utc(ms: u64) -> String {
    let secs = ms / 1000;
    let days = i64::try_from(secs / 86_400).unwrap_or(i64::MAX / 2);
    let rem = secs % 86_400;
    // Civil-from-days (H. Hinnant), days since 1970-01-01.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60
    )
}

/// A timestamp column: UTC text, or `-` when absent.
pub fn format_opt_utc(ms: Option<u64>) -> String {
    ms.map_or_else(|| "-".to_owned(), format_utc)
}

/// `revoked`, `expired` (its expiry is at or before `now_ms`) or `active`;
/// revoked wins.
pub fn device_state(d: &DeviceEntry, now_ms: u64) -> &'static str {
    if d.revoked_ms.is_some() {
        "revoked"
    } else if d.expires_ms.is_some_and(|e| e <= now_ms) {
        "expired"
    } else {
        "active"
    }
}

/// The kind column: the wire name, or `-` when the device has not said.
fn kind_name(kind: Option<ClientKind>) -> &'static str {
    match kind {
        Some(ClientKind::App) => "app",
        Some(ClientKind::Tray) => "tray",
        Some(ClientKind::Cli) => "cli",
        Some(ClientKind::Daemon) => "daemon",
        None => "-",
    }
}

/// The device list as an aligned table with a header row, or one line when
/// there are none. No trailing newline.
pub fn devices_table(devices: &[DeviceEntry], now_ms: u64) -> String {
    if devices.is_empty() {
        return "no paired devices".to_owned();
    }
    let mut rows = vec![
        [
            "ID",
            "NAME",
            "KIND",
            "CREATED",
            "LAST USED",
            "EXPIRES",
            "STATE",
        ]
        .map(str::to_owned),
    ];
    rows.extend(devices.iter().map(|d| {
        [
            d.id.clone(),
            d.name.clone(),
            kind_name(d.kind).to_owned(),
            format_utc(d.created_ms),
            format_opt_utc(d.last_used_ms),
            format_opt_utc(d.expires_ms),
            device_state(d, now_ms).to_owned(),
        ]
    }));
    aligned(&rows)
}

/// The linked peers as an aligned table with a header row, or one line when
/// there are none. No trailing newline.
pub fn peers_table(peers: &[PeerEntry]) -> String {
    if peers.is_empty() {
        return "no linked peers".to_owned();
    }
    let mut rows = vec![
        [
            "DAEMON ID",
            "LABEL",
            "DIRECTION",
            "STATE",
            "ROOMS",
            "CHANGED",
        ]
        .map(str::to_owned),
    ];
    rows.extend(peers.iter().map(|p| {
        let direction = match p.direction {
            PeerDirection::Dialed => "dialed",
            PeerDirection::Accepted => "accepted",
        };
        [
            p.daemon_id.clone(),
            p.label.clone(),
            direction.to_owned(),
            peer_state(p),
            on_off(p.rooms_allowed).to_owned(),
            // 0: a dialed link whose file could not be read has no time.
            format_opt_utc((p.changed_ms != 0).then_some(p.changed_ms)),
        ]
    }));
    aligned(&rows)
}

/// The link state, followed by `(reason)` when the daemon gave one.
fn peer_state(p: &PeerEntry) -> String {
    let state = match p.state {
        PeerLinkState::Connecting => "connecting",
        PeerLinkState::Live => "live",
        PeerLinkState::Offline => "offline",
        PeerLinkState::Paused => "paused",
        PeerLinkState::Incompatible => "incompatible",
        PeerLinkState::Refused => "refused",
    };
    match &p.reason {
        Some(reason) => format!("{state} ({reason})"),
        None => state.to_owned(),
    }
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// What `peers rooms` prints once the switch is set.
pub fn rooms_set(daemon_id: &str, allowed: bool) -> String {
    format!("rooms {} for {daemon_id}", on_off(allowed))
}

/// Rows as columns two spaces apart, each as wide as its longest cell.
fn aligned<const N: usize>(rows: &[[String; N]]) -> String {
    let widths: [usize; N] =
        std::array::from_fn(|i| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0));
    rows.iter()
        .map(|row| {
            let line = row
                .iter()
                .zip(widths)
                .map(|(cell, w)| format!("{cell:<w$}"))
                .collect::<Vec<_>>()
                .join("  ");
            line.trim_end().to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// What `pair` tells the human on stderr; the pairing string itself goes to
/// stdout alone and is never part of this.
pub fn pair_note(key_hash: &str) -> String {
    format!(
        "Pairing opened. The string on stdout is valid for 5 minutes and works once.\n\
         Paste it into the client's Add host dialog.\n\
         Public key hash: {key_hash}\n\
         Opening another pairing voids this one."
    )
}

/// A readable sentence for a refusal of the daemon; an unknown one is
/// returned as it came.
pub fn refusal_message(refusal: &str) -> String {
    let code = refusal.split(':').next().unwrap_or(refusal).trim();
    match code {
        "unknown_device" => {
            "no such device; run `skeind devices` to see the paired ones".to_owned()
        }
        "unknown_daemon" => {
            "no peer with that id is linked here; run `skeind peers` to see the linked ones"
                .to_owned()
        }
        "invalid_id" => "the daemon id is not valid".to_owned(),
        "invalid_name" => "the device name is not valid".to_owned(),
        "invalid_expiry" => "the expiry is not valid".to_owned(),
        "local_only" => "this command is only allowed over the daemon's local socket".to_owned(),
        "not_listening" => "the daemon is not listening for other devices; run `skeind accept \
                            on` or start skeind with `--listen <addr:port>` before pairing"
            .to_owned(),
        "address_required" => "no address to listen on is set; pass `--address <ip>` with one \
                               of this computer's addresses, preferably its address on a \
                               private VPN"
            .to_owned(),
        "invalid_address" => "the address is not an IP address".to_owned(),
        "invalid_port" => "the port must be between 1 and 65535".to_owned(),
        "invalid_workspace_root" => {
            format!("the workspace root cannot be used{}", detail(refusal))
        }
        "set_by_start_command" => "skeind's start command (`--listen` or `--workspace-root`) \
                                   decides this; change the start command instead"
            .to_owned(),
        "data_dir_not_private" => "skeind will not accept connections: its data folder can be \
                                   reached by other accounts on this computer; only your \
                                   account, SYSTEM and Administrators may have access. \
                                   After fixing the folder, run `skeind accept on` again; a \
                                   skeind started with --listen must be restarted."
            .to_owned(),
        "save_failed" => format!("the daemon could not save the setting{}", detail(refusal)),
        "superseded" => {
            "a newer change was started meanwhile; nothing was changed by this one".to_owned()
        }
        "tls_identity_unavailable" => format!(
            "the daemon has no TLS identity to pair with{}",
            detail(refusal)
        ),
        _ => refusal.to_owned(),
    }
}

/// What `pair` says of `not_listening` when the status shows that the
/// `--listen` address was refused, where `accept on` cannot help; else `None`.
pub fn pair_refused_start_message(status: &AcceptStatus) -> Option<String> {
    (status.set_by_start_command && status.unsupported.is_some()).then(|| {
        "the daemon is not listening for other devices: its data folder can be reached by other \
         accounts on this computer, so the --listen address was refused; only your account, \
         SYSTEM and Administrators may have access. After fixing the folder, restart skeind."
            .to_owned()
    })
}

/// `: <why>` of a `code: why` refusal, or nothing.
fn detail(refusal: &str) -> String {
    refusal
        .split_once(':')
        .map(|(_, detail)| format!(": {}", detail.trim()))
        .unwrap_or_default()
}

/// [`refusal_message`] for `peers revoke`, which only takes back a credential
/// accepted here: a peer this daemon only dials is listed too.
pub fn peer_revoke_refusal_message(refusal: &str) -> String {
    if refusal.split(':').next().unwrap_or(refusal).trim() == "unknown_daemon" {
        return "no credential for that peer is accepted here; run `skeind peers` to see the \
                accepted and dialed ones"
            .to_owned();
    }
    refusal_message(refusal)
}

/// One line for a failed connect.
pub fn connect_error_message(e: &ConnectError, identifier: &str, data_dir: &Path) -> String {
    match e {
        ConnectError::NotRunning => not_running(identifier, data_dir),
        ConnectError::Io(io) if io.kind() == std::io::ErrorKind::NotFound => {
            not_running(identifier, data_dir)
        }
        ConnectError::VersionMismatch { client, daemon, .. } => format!(
            "the running daemon and this skeind are different versions (protocol {daemon} \
             against {client}); use the skeind that came with the running Skein"
        ),
        other => other.to_string(),
    }
}

fn not_running(identifier: &str, data_dir: &Path) -> String {
    format!(
        "no daemon found for identifier {identifier} and data dir {}; --identifier and \
         --data-dir (or SKEIND_IDENTIFIER and SKEIND_DATA_DIR) must match the running daemon",
        data_dir.display()
    )
}

#[cfg(test)]
#[path = "render_tests.rs"]
mod tests;
