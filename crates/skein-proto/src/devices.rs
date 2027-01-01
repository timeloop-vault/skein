//! Replies of the `devices` request group (#977).

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::wire::ClientKind;

/// The answer to `devices.openPairing`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingOpened {
    /// The pasteable pairing string. It contains a SECRET one-time code: never
    /// log it.
    pub pairing: String,
    /// Epoch ms when the code stops working.
    pub expires_ms: u64,
    /// SHA-256 of the daemon certificate's public key (SPKI), lowercase hex.
    pub key_hash: String,
}

impl fmt::Debug for PairingOpened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingOpened")
            .field("pairing", &"<redacted>")
            .field("expires_ms", &self.expires_ms)
            .field("key_hash", &self.key_hash)
            .finish()
    }
}

const PAIRING_PREFIX: &str = "skeinpair1";
const KEY_HASH_LEN: usize = 64;

/// A pairing string taken apart. The code is a SECRET one-time code.
#[derive(Clone, PartialEq, Eq)]
pub struct ParsedPairing {
    pub code: String,
    /// SHA-256 of the daemon certificate's public key, lowercase hex.
    pub key_hash: String,
}

impl fmt::Debug for ParsedPairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ParsedPairing")
            .field("code", &"<redacted>")
            .field("key_hash", &self.key_hash)
            .finish()
    }
}

/// `skeinpair1.<code>.<key_hash>`: the string a host shows and a device pastes.
/// It contains the secret code: never log it.
#[must_use]
pub fn format_pairing_string(code: &str, key_hash: &str) -> String {
    format!("{PAIRING_PREFIX}.{code}.{key_hash}")
}

/// Takes a pairing string apart. Surrounding whitespace is ignored; anything
/// but exactly the shape [`format_pairing_string`] makes is `None`.
#[must_use]
pub fn parse_pairing_string(s: &str) -> Option<ParsedPairing> {
    let mut parts = s.trim().split('.');
    let (prefix, code, key_hash) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || prefix != PAIRING_PREFIX {
        return None;
    }
    let code_ok = !code.is_empty()
        && code
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    let hash_ok = key_hash.len() == KEY_HASH_LEN
        && key_hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    (code_ok && hash_ok).then(|| ParsedPairing {
        code: code.to_owned(),
        key_hash: key_hash.to_owned(),
    })
}

/// The JSON body of `POST /pair` on skeind's network listener (#979). It is an
/// HTTP body, not a frame, request or reply of the socket protocol, so it does
/// not change `PROTO_VERSION`. The code is a SECRET one-time code: never log it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairRequest {
    pub code: String,
    /// The name the device offers; the host's own name for the pairing wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
}

impl fmt::Debug for PairRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairRequest")
            .field("code", &"<redacted>")
            .field("device_name", &self.device_name)
            .finish()
    }
}

/// The 200 answer of `POST /pair` (#979). Like [`PairRequest`] it is an HTTP
/// body and changes no socket-protocol type. The token is a SECRET.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResponse {
    pub device_id: String,
    pub token: String,
    /// The persistent daemon id, as the hello reply carries it.
    pub daemon_id: String,
    /// The display host name, as the hello reply carries it.
    pub host_name: String,
}

impl fmt::Debug for PairResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairResponse")
            .field("device_id", &self.device_id)
            .field("token", &"<redacted>")
            .field("daemon_id", &self.daemon_id)
            .field("host_name", &self.host_name)
            .finish()
    }
}

/// One paired device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceEntry {
    pub id: String,
    pub name: String,
    pub created_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_ms: Option<u64>,
    /// The row is the caller's own device.
    pub own: bool,
    /// Live connection count.
    pub connections: u32,
    /// From the device's last hello over the network. It is what the device
    /// says about itself: display only, never used for a decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<ClientKind>,
}

/// The answer to `devices.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceList {
    pub devices: Vec<DeviceEntry>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn pairing_opened_wire_form() {
        let p = PairingOpened {
            pairing: "skein-pair:secret".into(),
            expires_ms: 5,
            key_hash: "ab".into(),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(
            v,
            json!({"pairing": "skein-pair:secret", "expiresMs": 5, "keyHash": "ab"})
        );
        assert_eq!(serde_json::from_value::<PairingOpened>(v).unwrap(), p);
    }

    #[test]
    fn pairing_opened_debug_hides_the_pairing() {
        let p = PairingOpened {
            pairing: "skein-pair:secret".into(),
            expires_ms: 5,
            key_hash: "ab".into(),
        };
        let s = format!("{p:?}");
        assert!(!s.contains("skein-pair:secret"), "{s}");
        assert!(s.contains("<redacted>"), "{s}");
        assert!(s.contains("key_hash"), "{s}");
    }

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    const CODE: &str = "AbC_def-GHI0123456789a";

    #[test]
    fn pairing_string_round_trips() {
        let s = format_pairing_string(CODE, HASH);
        assert_eq!(s, format!("skeinpair1.{CODE}.{HASH}"));
        let p = parse_pairing_string(&s).unwrap();
        assert_eq!(p.code, CODE);
        assert_eq!(p.key_hash, HASH);
        let shown = format!("{p:?}");
        assert!(!shown.contains(CODE), "{shown}");
    }

    #[test]
    fn pairing_string_accepts_surrounding_whitespace() {
        let s = format!("  \tskeinpair1.{CODE}.{HASH}\r\n");
        assert!(parse_pairing_string(&s).is_some());
    }

    #[test]
    fn pairing_string_rejects_other_shapes() {
        let upper = HASH.to_uppercase();
        let cases = [
            String::new(),
            format!("skein-pair1.{CODE}.{HASH}"),
            format!("SKEINPAIR1.{CODE}.{HASH}"),
            format!("{CODE}.{HASH}"),
            format!("skeinpair1.{CODE}.{HASH}.extra"),
            format!("skeinpair1.{CODE}"),
            format!("skeinpair1..{HASH}"),
            format!("skeinpair1.{CODE}.{upper}"),
            format!("skeinpair1.{CODE}.{}", &HASH[..63]),
            format!("skeinpair1.{CODE}.{HASH}0"),
            format!("skeinpair1.{CODE}.{}g", &HASH[..63]),
            format!("skeinpair1.ab+c.{HASH}"),
            format!("skeinpair1.ab c.{HASH}"),
            format!("skeinpair1.{CODE}.{HASH} x"),
        ];
        for c in cases {
            assert!(parse_pairing_string(&c).is_none(), "accepted {c:?}");
        }
    }

    #[test]
    fn pair_request_parses_with_and_without_a_name() {
        let bare: PairRequest = serde_json::from_str(r#"{"code":"x"}"#).unwrap();
        assert_eq!(bare.code, "x");
        assert_eq!(bare.device_name, None);
        let named: PairRequest = serde_json::from_str(r#"{"code":"x","deviceName":"y"}"#).unwrap();
        assert_eq!(named.device_name.as_deref(), Some("y"));
        assert!(serde_json::from_str::<PairRequest>(r#"{"deviceName":"y"}"#).is_err());
    }

    #[test]
    fn pair_response_wire_keys() {
        let r = PairResponse {
            device_id: "d".into(),
            token: "t".into(),
            daemon_id: "a".into(),
            host_name: "h".into(),
        };
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            json!({"deviceId": "d", "token": "t", "daemonId": "a", "hostName": "h"})
        );
    }

    #[test]
    fn pair_types_debug_hide_the_secrets() {
        let req = PairRequest {
            code: "secret-code-1".into(),
            device_name: Some("phone".into()),
        };
        let shown = format!("{req:?}");
        assert!(!shown.contains("secret-code-1"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
        let res = PairResponse {
            device_id: "d".into(),
            token: "secret-token-1".into(),
            daemon_id: "a".into(),
            host_name: "h".into(),
        };
        let shown = format!("{res:?}");
        assert!(!shown.contains("secret-token-1"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
    }

    #[test]
    fn device_list_wire_form() {
        let list = DeviceList {
            devices: vec![
                DeviceEntry {
                    id: "d1".into(),
                    name: "phone".into(),
                    created_ms: 1,
                    last_used_ms: Some(2),
                    expires_ms: Some(3),
                    revoked_ms: Some(4),
                    own: true,
                    connections: 2,
                    kind: Some(ClientKind::App),
                },
                DeviceEntry {
                    id: "d2".into(),
                    name: "tablet".into(),
                    created_ms: 1,
                    last_used_ms: None,
                    expires_ms: None,
                    revoked_ms: None,
                    own: false,
                    connections: 0,
                    kind: None,
                },
            ],
        };
        let v = serde_json::to_value(&list).unwrap();
        assert_eq!(
            v,
            json!({"devices": [
                {"id": "d1", "name": "phone", "createdMs": 1, "lastUsedMs": 2,
                 "expiresMs": 3, "revokedMs": 4, "own": true, "connections": 2,
                 "kind": "app"},
                {"id": "d2", "name": "tablet", "createdMs": 1, "own": false,
                 "connections": 0}
            ]})
        );
        assert_eq!(serde_json::from_value::<DeviceList>(v).unwrap(), list);
    }
}
