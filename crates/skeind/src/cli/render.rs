//! Everything the host commands print, as pure functions over data: no IO,
//! no clock (the caller passes `now_ms`), so each is unit-testable.

use std::path::Path;

use skein_client::ConnectError;
use skein_proto::devices::DeviceEntry;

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

/// The device list as an aligned table with a header row, or one line when
/// there are none. No trailing newline.
pub fn devices_table(devices: &[DeviceEntry], now_ms: u64) -> String {
    if devices.is_empty() {
        return "no paired devices".to_owned();
    }
    let mut rows =
        vec![["ID", "NAME", "CREATED", "LAST USED", "EXPIRES", "STATE"].map(str::to_owned)];
    rows.extend(devices.iter().map(|d| {
        [
            d.id.clone(),
            d.name.clone(),
            format_utc(d.created_ms),
            format_opt_utc(d.last_used_ms),
            format_opt_utc(d.expires_ms),
            device_state(d, now_ms).to_owned(),
        ]
    }));
    let widths: [usize; 6] =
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
        "invalid_name" => "the device name is not valid".to_owned(),
        "invalid_expiry" => "the expiry is not valid".to_owned(),
        "local_only" => "this command is only allowed over the daemon's local socket".to_owned(),
        "not_listening" => "the daemon is not listening for other devices; start skeind with \
                            `--listen <addr:port>` before pairing"
            .to_owned(),
        "tls_identity_unavailable" => format!(
            "the daemon has no TLS identity to pair with{}",
            refusal
                .split_once(':')
                .map(|(_, detail)| format!(": {}", detail.trim()))
                .unwrap_or_default()
        ),
        _ => refusal.to_owned(),
    }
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
