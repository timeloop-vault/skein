//! The host list and the validation of what a user types for one.

use std::fmt;
use std::net::Ipv6Addr;

use serde::{Deserialize, Serialize};

/// One paired remote host. These fields are the whole file format: no token,
/// ever (the device token is the keychain's, the peer token the local
/// daemon's). A credential id is a name, not a secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HostEntry {
    pub(crate) daemon_id: String,
    pub(crate) name: String,
    /// Host name or IP, no port. An IPv6 literal is stored without brackets.
    pub(crate) address: String,
    pub(crate) port: u16,
    /// SHA-256 of the host's TLS public key, lowercase hex.
    pub(crate) key_hash: String,
    pub(crate) device_id: String,
    pub(crate) enabled: bool,
    /// The peer credential this host minted for the local daemon's link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) peer_credential_id: Option<String>,
    /// A peer credential on this host that is still to be revoked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) pending_revoke: Option<String>,
}

impl HostEntry {
    /// `host:port`, with an IPv6 literal bracketed.
    pub(crate) fn addr(&self) -> String {
        format_addr(&self.address, self.port)
    }
}

/// `host:port` for a validated address.
pub(crate) fn format_addr(address: &str, port: u16) -> String {
    if address.contains(':') {
        format!("[{address}]:{port}")
    } else {
        format!("{address}:{port}")
    }
}

/// Ordered, insertion order kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct HostList {
    hosts: Vec<HostEntry>,
}

impl HostList {
    /// Replaces the entry with the same daemon id in place, else appends.
    pub(crate) fn upsert(&mut self, entry: HostEntry) {
        match self
            .hosts
            .iter_mut()
            .find(|h| h.daemon_id == entry.daemon_id)
        {
            Some(slot) => *slot = entry,
            None => self.hosts.push(entry),
        }
    }

    pub(crate) fn remove(&mut self, daemon_id: &str) -> Option<HostEntry> {
        let at = self.hosts.iter().position(|h| h.daemon_id == daemon_id)?;
        Some(self.hosts.remove(at))
    }

    pub(crate) fn set_enabled(&mut self, daemon_id: &str, enabled: bool) -> Option<&HostEntry> {
        let host = self.hosts.iter_mut().find(|h| h.daemon_id == daemon_id)?;
        host.enabled = enabled;
        Some(host)
    }

    pub(crate) fn get(&self, daemon_id: &str) -> Option<&HostEntry> {
        self.hosts.iter().find(|h| h.daemon_id == daemon_id)
    }

    pub(crate) fn get_mut(&mut self, daemon_id: &str) -> Option<&mut HostEntry> {
        self.hosts.iter_mut().find(|h| h.daemon_id == daemon_id)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &HostEntry> {
        self.hosts.iter()
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.hosts.len()
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }
}

/// Why an address was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AddressError {
    Empty,
    Whitespace,
    Scheme,
    Path,
    EmbeddedPort,
    BadCharacters,
    BadIpv6,
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "the address is empty",
            Self::Whitespace => "the address must not contain spaces",
            Self::Scheme => "give a host name or IP address, without a scheme such as https://",
            Self::Path => "give a host name or IP address, without a path",
            Self::EmbeddedPort => "give the port in its own field, not in the address",
            Self::BadCharacters => "the address has characters a host name cannot have",
            Self::BadIpv6 => "the IPv6 address is not valid",
        })
    }
}

/// The port was not 1..=65535.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PortError;

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the port must be a number from 1 to 65535")
    }
}

/// Trims and checks a host name or IP. IPv6 may come bracketed; the result
/// has no brackets. Returns the form to store.
pub(crate) fn validate_address(input: &str) -> Result<String, AddressError> {
    let s = input.trim();
    if s.is_empty() {
        return Err(AddressError::Empty);
    }
    if s.chars().any(char::is_whitespace) {
        return Err(AddressError::Whitespace);
    }
    if s.contains("://") {
        return Err(AddressError::Scheme);
    }
    if s.contains(['/', '?', '#', '@']) {
        return Err(AddressError::Path);
    }
    if let Some(rest) = s.strip_prefix('[') {
        let Some((inner, after)) = rest.split_once(']') else {
            return Err(AddressError::BadIpv6);
        };
        if !after.is_empty() {
            return Err(if after.starts_with(':') {
                AddressError::EmbeddedPort
            } else {
                AddressError::BadIpv6
            });
        }
        return inner
            .parse::<Ipv6Addr>()
            .map(|ip| ip.to_string())
            .map_err(|_| AddressError::BadIpv6);
    }
    if let Ok(ip) = s.parse::<Ipv6Addr>() {
        return Ok(ip.to_string());
    }
    if s.contains(':') {
        return Err(AddressError::EmbeddedPort);
    }
    let ok = s
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'));
    if ok {
        Ok(s.to_string())
    } else {
        Err(AddressError::BadCharacters)
    }
}

/// 1..=65535.
pub(crate) fn validate_port(port: u32) -> Result<u16, PortError> {
    u16::try_from(port)
        .ok()
        .filter(|p| *p != 0)
        .ok_or(PortError)
}
