use std::time::Duration;

use serde_json::Value;
use skein_client::PairError;

use super::keychain::{KeychainError, MemoryTokenStore, TokenStore};
use super::model::{AddressError, HostEntry, HostList, validate_address, validate_port};
use super::pair_error::{HostError, HostErrorCode, from_pair_error};
use super::store;

fn entry(id: &str) -> HostEntry {
    HostEntry {
        daemon_id: id.to_string(),
        name: format!("host {id}"),
        address: "example.test".to_string(),
        port: 7000,
        key_hash: "ab".repeat(32),
        device_id: format!("dev-{id}"),
        enabled: true,
        peer_credential_id: None,
        pending_revoke: None,
    }
}

fn ids(list: &HostList) -> Vec<&str> {
    list.iter().map(|h| h.daemon_id.as_str()).collect()
}

#[test]
fn upsert_replaces_in_place_and_appends() {
    let mut list = HostList::default();
    list.upsert(entry("a"));
    list.upsert(entry("b"));
    list.upsert(entry("c"));
    let mut changed = entry("b");
    changed.name = "renamed".into();
    list.upsert(changed);
    assert_eq!(ids(&list), ["a", "b", "c"]);
    assert_eq!(list.get("b").unwrap().name, "renamed");
    assert_eq!(list.len(), 3);
}

#[test]
fn remove_and_enable() {
    let mut list = HostList::default();
    list.upsert(entry("a"));
    list.upsert(entry("b"));
    assert!(list.set_enabled("a", false).is_some_and(|h| !h.enabled));
    assert!(!list.get("a").unwrap().enabled);
    assert!(list.set_enabled("zz", true).is_none());
    assert_eq!(list.remove("a").map(|h| h.daemon_id), Some("a".to_string()));
    assert!(list.remove("a").is_none());
    assert_eq!(ids(&list), ["b"]);
}

#[test]
fn addr_brackets_ipv6() {
    let mut e = entry("a");
    assert_eq!(e.addr(), "example.test:7000");
    e.address = "fe80::1".into();
    assert_eq!(e.addr(), "[fe80::1]:7000");
}

#[test]
fn address_table() {
    let ok = [
        ("example.test", "example.test"),
        ("  10.0.0.5 ", "10.0.0.5"),
        ("my_host-1.lan", "my_host-1.lan"),
        ("::1", "::1"),
        ("[::1]", "::1"),
        ("[2001:db8::2]", "2001:db8::2"),
    ];
    for (input, want) in ok {
        assert_eq!(validate_address(input).as_deref(), Ok(want), "{input}");
    }
    let bad = [
        ("", AddressError::Empty),
        ("   ", AddressError::Empty),
        ("a b", AddressError::Whitespace),
        ("https://host", AddressError::Scheme),
        ("host/path", AddressError::Path),
        ("user@host", AddressError::Path),
        ("host:7000", AddressError::EmbeddedPort),
        ("[::1]:7000", AddressError::EmbeddedPort),
        ("[::1", AddressError::BadIpv6),
        ("[nope]", AddressError::BadIpv6),
        ("ho$t", AddressError::BadCharacters),
    ];
    for (input, want) in bad {
        assert_eq!(validate_address(input), Err(want), "{input}");
    }
}

#[test]
fn port_table() {
    assert_eq!(validate_port(1).unwrap(), 1);
    assert_eq!(validate_port(65535).unwrap(), 65535);
    assert!(validate_port(0).is_err());
    assert!(validate_port(65536).is_err());
}

#[test]
fn serialized_entry_has_exactly_the_seven_fields() {
    let v = serde_json::to_value(entry("a")).unwrap();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "address", "daemonId", "deviceId", "enabled", "keyHash", "name", "port"
        ]
    );
}

#[test]
fn store_round_trip_and_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    assert!(store::load(dir.path()).unwrap().is_empty());
    let mut list = HostList::default();
    list.upsert(entry("a"));
    list.upsert(entry("b"));
    store::save(dir.path(), &list).unwrap();
    assert_eq!(store::load(dir.path()).unwrap(), list);
    assert!(!dir.path().join("hosts.json.tmp").exists());
    let raw = std::fs::read_to_string(store::file_path(dir.path())).unwrap();
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert!(v.get("hosts").is_some());
}

#[test]
fn corrupt_file_is_an_error_naming_it_and_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = store::file_path(dir.path());
    std::fs::write(&path, "{ not json").unwrap();
    let err = store::load(dir.path()).unwrap_err();
    assert!(err.to_string().contains("hosts.json"), "{err}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
}

#[test]
fn memory_store_behaviour() {
    let s = MemoryTokenStore::new();
    assert_eq!(s.get("d").unwrap(), None);
    s.set("d", "tok").unwrap();
    assert_eq!(s.get("d").unwrap().as_deref(), Some("tok"));
    s.delete("d").unwrap();
    s.delete("d").unwrap();
    assert_eq!(s.get("d").unwrap(), None);
    s.probe().unwrap();
    s.set_unavailable(true);
    assert!(matches!(s.get("d"), Err(KeychainError::Unavailable(_))));
    assert!(matches!(s.probe(), Err(KeychainError::Unavailable(_))));
    s.set_unavailable(false);
    s.probe().unwrap();
}

#[test]
fn keychain_error_display_has_no_token() {
    let token = "s3cret-token-value";
    let s = MemoryTokenStore::new();
    s.set("d", token).unwrap();
    s.set_unavailable(true);
    let e = s.set("d", token).unwrap_err();
    assert!(!e.to_string().contains(token));
    assert!(!format!("{e:?}").contains(token));
    let h = HostError::from(e);
    assert!(!h.message.contains(token));
    assert_eq!(h.code, HostErrorCode::NoKeychain);
    assert_eq!(
        HostError::from(KeychainError::Failed("x".into())).code,
        HostErrorCode::KeychainFailed
    );
}

#[test]
fn every_pair_error_maps_to_its_code() {
    use HostErrorCode as C;
    let io = || std::io::Error::other("x");
    let cases = [
        (PairError::InvalidEndpoint("x".into()), C::InvalidAddress),
        (PairError::Io(io()), C::Unreachable),
        (PairError::KeyMismatch, C::KeyMismatch),
        (PairError::Tls("x".into()), C::Unreachable),
        (PairError::Refused, C::PairingRefused),
        (PairError::InvalidName, C::InvalidName),
        (PairError::BadRequest, C::Protocol),
        (PairError::RateLimited { retry_after: None }, C::RateLimited),
        (PairError::Server(500), C::ServerError),
        (PairError::Interrupted, C::Interrupted),
        (PairError::Timeout, C::Timeout),
        (PairError::Protocol("x".into()), C::Protocol),
    ];
    for (err, code) in cases {
        assert_eq!(from_pair_error(&err).code, code, "{err}");
    }
}

#[test]
fn rate_limit_carries_retry_and_json_shape() {
    let e = from_pair_error(&PairError::RateLimited {
        retry_after: Some(Duration::from_secs(42)),
    });
    assert_eq!(e.retry_after_secs, Some(42));
    let v = serde_json::to_value(&e).unwrap();
    assert_eq!(v["code"], "rate_limited");
    assert_eq!(v["retryAfterSecs"], 42);
    let v = serde_json::to_value(HostError::invalid_pairing_string()).unwrap();
    assert_eq!(v["code"], "invalid_pairing_string");
    assert!(v["retryAfterSecs"].is_null());
}
