use serde::{Deserialize, Serialize};

use super::error::WireError;
use crate::PROTO_VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClientKind {
    App,
    Tray,
    Cli,
    /// A peer daemon on a link (#1107).
    Daemon,
}

/// Which daemon-to-client requests a client can answer (#797).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Capability {
    Design,
    Capture,
    FilesDirty,
    /// Answers `ClientCall::Peer` (#1107); only a `Daemon` client has it.
    Peer,
}

/// The first frame a client sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub proto_version: u32,
    pub client_kind: ClientKind,
    #[serde(default)]
    pub capabilities: Vec<Capability>,
    /// The dialing daemon's persistent id (#1107); only a peer sends it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daemon_id: Option<String>,
}

impl Hello {
    /// A hello for this build's [`PROTO_VERSION`].
    #[must_use]
    pub fn new(client_kind: ClientKind, capabilities: Vec<Capability>) -> Self {
        Self {
            proto_version: PROTO_VERSION,
            client_kind,
            capabilities,
            daemon_id: None,
        }
    }
}

/// The operating system a daemon runs on (#1209).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HostOs {
    Windows,
    Macos,
    Linux,
    /// Any other system, and a name this build does not know.
    #[serde(other)]
    Other,
}

impl HostOs {
    /// The system this code was built for.
    #[must_use]
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Macos
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }
}

/// The daemon's answer to a hello.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum HelloReply {
    #[serde(rename_all = "camelCase")]
    Ok {
        proto_version: u32,
        build: String,
        instance_id: String,
        /// Persistent across daemon restarts (#976), unlike `instance_id`.
        #[serde(default)]
        daemon_id: String,
        /// Display only (#976).
        #[serde(default)]
        host_name: String,
        /// Absent = unknown: a daemon that does not say (#1209).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        os: Option<HostOs>,
    },
    #[serde(rename_all = "camelCase")]
    Refused {
        proto_version: u32,
        client_proto_version: u32,
        message: String,
        /// Absent = version mismatch; otherwise a refusal code such as
        /// `self_link`, `wrong_daemon` or `peer_scope` (#1107).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
}

/// Step one of parsing either hello message: only `protoVersion`, every
/// other field ignored, so a mismatch can be named whatever else changed.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProtoVersionProbe {
    pub proto_version: u32,
}

/// Reads only `protoVersion` out of a hello or hello-reply payload.
///
/// # Errors
/// `BadJson` when it is not JSON or has no numeric `protoVersion`.
pub fn peek_proto_version(payload: &[u8]) -> Result<u32, WireError> {
    Ok(serde_json::from_slice::<ProtoVersionProbe>(payload)?.proto_version)
}

/// Step two on the daemon: the full client hello.
///
/// # Errors
/// `BadJson`.
pub fn parse_hello(payload: &[u8]) -> Result<Hello, WireError> {
    Ok(serde_json::from_slice(payload)?)
}

/// Step two on the client: the full daemon reply.
///
/// # Errors
/// `BadJson`.
pub fn parse_hello_reply(payload: &[u8]) -> Result<HelloReply, WireError> {
    Ok(serde_json::from_slice(payload)?)
}

/// The refusal text, naming both versions; daemon and client share it.
#[must_use]
pub fn refused_message(daemon: u32, client: u32) -> String {
    format!(
        "protocol version mismatch: daemon speaks {daemon}, client speaks {client}; \
         update the older side so both match"
    )
}

/// The `refused` reply a daemon sends (then closes) for a client that speaks
/// `client_proto_version`.
#[must_use]
pub fn refused_reply(client_proto_version: u32) -> HelloReply {
    HelloReply::Refused {
        proto_version: PROTO_VERSION,
        client_proto_version,
        message: refused_message(PROTO_VERSION, client_proto_version),
        code: None,
    }
}
