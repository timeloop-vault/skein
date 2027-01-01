//! The devices group (#977): pairing and the paired devices. Store and key
//! file access, so on the blocking pool. Nothing here logs a code, a pairing
//! string or a token.

use skein_proto::Response;
use skein_proto::devices::{DeviceEntry, DeviceList, PairingOpened, format_pairing_string};
use skein_proto::request::DevicesRequest;

use super::{ConnectionOrigin, Dispatcher, blocking, json};
use crate::db::DeviceRow;
use crate::devices::Devices;
use crate::tls_identity::TlsIdentity;

pub(super) async fn dispatch(
    d: &Dispatcher,
    origin: &ConnectionOrigin,
    request: DevicesRequest,
) -> Response {
    match request {
        DevicesRequest::OpenPairing {
            name,
            expires_in_secs,
        } => {
            // First, before a key is made or a pairing opened: only the
            // owner at the local socket may start a pairing (D11).
            if *origin != ConnectionOrigin::Local {
                return Err("local_only".to_owned());
            }
            // Then, before any key is made: a daemon with no network
            // listener has nobody to pair with (#978).
            if d.accept.listening().is_none() {
                return Err("not_listening".to_owned());
            }
            // Next, still before any key is made: a bad name or expiry.
            Devices::validate_pairing_request(name.as_deref(), expires_in_secs)?;
            let devices = d.devices.clone();
            let data_dir = d.data_dir.clone();
            json(
                &blocking(move || {
                    // The identity first: a key failure must not void a
                    // pairing that is already open.
                    let identity = TlsIdentity::load_or_create(&data_dir)
                        .map_err(|e| format!("tls_identity_unavailable: {e}"))?;
                    let opened = devices.open_pairing(name, expires_in_secs, now_ms())?;
                    let key_hash = identity.spki_sha256_hex().to_owned();
                    Ok(PairingOpened {
                        pairing: format_pairing_string(opened.code.expose(), &key_hash),
                        expires_ms: ms(opened.expires_ms),
                        key_hash,
                    })
                })
                .await?,
            )
        }
        DevicesRequest::List => {
            let devices = d.devices.clone();
            let rows = blocking(move || devices.list()).await?;
            json(&DeviceList {
                devices: rows
                    .iter()
                    .map(|r| entry(r, origin, d.devices.connection_count(&r.id)))
                    .collect(),
            })
        }
        DevicesRequest::Revoke { device_id } => {
            let devices = d.devices.clone();
            blocking(move || devices.revoke(&device_id, now_ms())).await?;
            json(&())
        }
    }
}

fn now_ms() -> i64 {
    crate::review::now_ms()
}

/// An epoch ms from the store; a negative one reads as 0.
fn ms(v: i64) -> u64 {
    u64::try_from(v).unwrap_or(0)
}

fn entry(row: &DeviceRow, origin: &ConnectionOrigin, connections: usize) -> DeviceEntry {
    DeviceEntry {
        id: row.id.clone(),
        name: row.name.clone(),
        created_ms: ms(row.created_ms),
        last_used_ms: row.last_used_ms.map(ms),
        expires_ms: row.expires_ms.map(ms),
        revoked_ms: row.revoked_ms.map(ms),
        own: matches!(origin, ConnectionOrigin::Remote { device_id } if *device_id == row.id),
        connections: u32::try_from(connections).unwrap_or(u32::MAX),
        kind: row.kind,
    }
}

/// Whether `request` can await anything that yields (#920). Every command
/// reads or writes the device store (or the key files) on the blocking pool.
/// No wildcard: a new command has to decide.
pub(super) fn yields(request: &DevicesRequest) -> bool {
    match request {
        DevicesRequest::OpenPairing { .. }
        | DevicesRequest::List
        | DevicesRequest::Revoke { .. } => true,
    }
}
