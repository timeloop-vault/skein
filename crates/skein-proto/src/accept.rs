//! Replies and events of the `accept` request group (#1208): whether this
//! daemon accepts connections over the network.

use serde::{Deserialize, Serialize};

/// The port the setting listens on until the user picks another.
pub const DEFAULT_ACCEPT_PORT: u16 = 7443;

/// Name of the event [`AcceptChanged`] is broadcast on.
pub const ACCEPT_CHANGED_EVENT: &str = "skein://accept-changed";

/// Name of the event [`DevicePaired`] is broadcast on.
pub const DEVICE_PAIRED_EVENT: &str = "skein://device-paired";

/// Where the network listener stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AcceptState {
    Off,
    Listening,
    /// Wanted and not listening: a bind failed, or (with no `error`) the
    /// next attempt has not answered yet.
    Retrying,
}

/// The answer to `accept.status` and `accept.set`. With `--listen` or
/// `--workspace-root`, `address`, `port` and `workspace_root` report what is
/// in force.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(clippy::struct_excessive_bools)] // a wire record of independent facts
pub struct AcceptStatus {
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub port: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root: Option<String>,
    pub state: AcceptState,
    /// The bound `ip:port`, only when `state` is `listening`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listening: Option<String>,
    /// Why it is retrying, or why the settings could not be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The stored workspace root is unusable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_root_error: Option<String>,
    /// `--listen` decides the listener.
    pub set_by_start_command: bool,
    /// `--workspace-root` decides the root.
    pub workspace_root_set_by_start_command: bool,
    /// The refusal code when the daemon's last check before opening a
    /// listener, `--listen`'s included, kept it closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unsupported: Option<String>,
    /// Distinct paired devices with a live connection.
    pub connected_devices: u32,
    /// An app client on this machine is connected; one over the network does
    /// not count.
    #[serde(default)]
    pub app_connected: bool,
}

/// The answer to `accept.localInfo`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptLocalInfo {
    /// The addresses other machines might reach this computer on.
    pub addresses: Vec<LocalAddress>,
    /// The running daemon's executable, as a firewall asks about it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAddress {
    pub address: String,
    pub interface: String,
}

/// The accept settings or state changed. Empty ON PURPOSE: every client,
/// remote ones too, receives events, but the status is local only, so a local
/// client reads it again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptChanged {}

/// A device paired.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DevicePaired {
    pub device_id: String,
    pub name: String,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_full_status_wire_form() {
        let status = AcceptStatus {
            enabled: true,
            address: Some("192.168.1.2".into()),
            port: DEFAULT_ACCEPT_PORT,
            workspace_root: Some("/ws".into()),
            state: AcceptState::Listening,
            listening: Some("192.168.1.2:7443".into()),
            error: Some("e".into()),
            workspace_root_error: Some("w".into()),
            set_by_start_command: true,
            workspace_root_set_by_start_command: true,
            unsupported: Some("data_dir_not_private".into()),
            connected_devices: 2,
            app_connected: true,
        };
        let v = serde_json::to_value(&status).unwrap();
        assert_eq!(
            v,
            json!({"enabled": true, "address": "192.168.1.2", "port": 7443,
                "workspaceRoot": "/ws", "state": "listening",
                "listening": "192.168.1.2:7443", "error": "e",
                "workspaceRootError": "w", "setByStartCommand": true,
                "workspaceRootSetByStartCommand": true,
                "unsupported": "data_dir_not_private", "connectedDevices": 2,
                "appConnected": true})
        );
        assert_eq!(serde_json::from_value::<AcceptStatus>(v).unwrap(), status);
    }

    #[test]
    fn an_off_status_omits_what_is_absent() {
        let v = json!({"enabled": false, "port": 7443, "state": "off",
            "setByStartCommand": false, "workspaceRootSetByStartCommand": false,
            "connectedDevices": 0, "appConnected": false});
        let status: AcceptStatus = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(status.state, AcceptState::Off);
        assert_eq!(serde_json::to_value(&status).unwrap(), v);
        assert_eq!(
            serde_json::to_value(AcceptState::Retrying).unwrap(),
            json!("retrying")
        );
    }

    #[test]
    fn local_info_wire_form() {
        let info = AcceptLocalInfo {
            addresses: vec![LocalAddress {
                address: "192.168.1.2".into(),
                interface: "eth0".into(),
            }],
            program: Some("/opt/skeind".into()),
        };
        let v = serde_json::to_value(&info).unwrap();
        assert_eq!(
            v,
            json!({"addresses": [{"address": "192.168.1.2", "interface": "eth0"}],
                "program": "/opt/skeind"})
        );
        assert_eq!(serde_json::from_value::<AcceptLocalInfo>(v).unwrap(), info);
    }

    #[test]
    fn event_payloads_wire_form() {
        assert_eq!(serde_json::to_value(AcceptChanged {}).unwrap(), json!({}));
        assert_eq!(
            serde_json::to_value(DevicePaired {
                device_id: "d1".into(),
                name: "phone".into(),
            })
            .unwrap(),
            json!({"deviceId": "d1", "name": "phone"})
        );
    }
}
