//! Device requests (#977): pairing a remote client with the daemon, and
//! listing and revoking the devices already paired.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DevicesRequest {
    /// Opens a pairing: a one-time code and the daemon's key hash, as a
    /// `PairingOpened`. `name` is the host-given device name;
    /// `expires_in_secs` is the lifetime of the device TOKEN minted from this
    /// pairing (absent = no expiry), not of the code. Refusals: `local_only`
    /// (from a non-local connection), `invalid_name`, `invalid_expiry`.
    OpenPairing {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        expires_in_secs: Option<u64>,
    },
    /// Every device, as a `DeviceList`.
    List,
    /// Revokes a device. Refusal: `unknown_device`.
    Revoke { device_id: String },
}

impl DevicesRequest {
    /// The command's name within the group.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::OpenPairing { .. } => "openPairing",
            Self::List => "list",
            Self::Revoke { .. } => "revoke",
        }
    }
}
