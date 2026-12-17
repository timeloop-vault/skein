use std::path::Path;

use super::*;

fn entry(id: &str, name: &str) -> DeviceEntry {
    DeviceEntry {
        id: id.into(),
        name: name.into(),
        created_ms: 0,
        last_used_ms: None,
        expires_ms: None,
        revoked_ms: None,
        own: false,
        connections: 0,
    }
}

const MIN: u64 = 60_000;

#[test]
fn format_utc_table() {
    let cases = [
        (0, "1970-01-01 00:00"),
        (59_999, "1970-01-01 00:00"),
        (MIN, "1970-01-01 00:01"),
        (86_400_000 - 1, "1970-01-01 23:59"),
        (951_782_400_000, "2000-02-29 00:00"),
        (1_709_164_800_000, "2024-02-29 00:00"),
        (
            1_709_164_800_000 + 23 * 3_600_000 + 59 * MIN,
            "2024-02-29 23:59",
        ),
        (1_709_251_200_000, "2024-03-01 00:00"),
        (4_107_542_400_000, "2100-03-01 00:00"),
        (4_107_456_000_000, "2100-02-28 00:00"),
        (1_767_225_600_000, "2026-01-01 00:00"),
        (1_781_700_960_000, "2026-06-17 12:56"),
    ];
    for (ms, want) in cases {
        assert_eq!(format_utc(ms), want, "{ms}");
    }
}

#[test]
fn format_opt_utc_dashes_when_absent() {
    assert_eq!(format_opt_utc(None), "-");
    assert_eq!(format_opt_utc(Some(0)), "1970-01-01 00:00");
}

#[test]
fn device_state_cases() {
    let now = 1_000;
    let mut d = entry("a", "a");
    assert_eq!(device_state(&d, now), "active");
    d.expires_ms = Some(now + 1);
    assert_eq!(device_state(&d, now), "active");
    d.expires_ms = Some(now);
    assert_eq!(device_state(&d, now), "expired", "exactly at the boundary");
    d.expires_ms = Some(now - 1);
    assert_eq!(device_state(&d, now), "expired");
    d.revoked_ms = Some(5);
    assert_eq!(
        device_state(&d, now),
        "revoked",
        "revoked wins over expired"
    );
    d.expires_ms = None;
    assert_eq!(device_state(&d, now), "revoked");
}

#[test]
fn empty_list_text() {
    assert_eq!(devices_table(&[], 0), "no paired devices");
}

#[test]
fn table_has_header_dashes_and_alignment() {
    let mut a = entry("d1", "phone");
    a.created_ms = 1_709_164_800_000;
    let mut b = entry("device-two", "a rather long device name");
    b.created_ms = 0;
    b.last_used_ms = Some(MIN);
    b.expires_ms = Some(2 * MIN);
    b.revoked_ms = Some(3);
    let table = devices_table(&[a, b], 10 * MIN);
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 3, "{table}");
    assert!(lines[0].starts_with("ID"), "{table}");
    for h in ["NAME", "CREATED", "LAST USED", "EXPIRES", "STATE"] {
        assert!(lines[0].contains(h), "{table}");
    }
    assert!(lines[1].contains("2024-02-29 00:00"), "{table}");
    assert!(lines[1].contains("  -  "), "absent values show -: {table}");
    assert!(lines[2].contains("1970-01-01 00:01"), "{table}");
    assert!(lines[2].ends_with("revoked"), "{table}");
    // Every column starts at the same offset on every row.
    for col in ["NAME", "CREATED", "LAST USED", "EXPIRES", "STATE"] {
        let at = lines[0].find(col).unwrap();
        assert!(
            lines[1..]
                .iter()
                .all(|l| l.chars().nth(at - 1) == Some(' ') && l.chars().nth(at) != Some(' ')),
            "column {col} is misaligned:\n{table}"
        );
    }
    assert!(!table.ends_with('\n'));
    assert!(lines.iter().all(|l| *l == l.trim_end()), "{table}");
}

#[test]
fn pair_note_names_the_hash_and_no_secret() {
    let hash = "ab".repeat(32);
    let note = pair_note(&hash);
    assert!(note.contains(&hash));
    assert!(note.contains("5 minutes"));
    assert!(note.contains("once"));
    assert!(note.contains("voids this one"));
    assert!(!note.contains("skeinpair1"));
}

#[test]
fn refusal_messages() {
    assert!(refusal_message("unknown_device").contains("no such device"));
    assert!(refusal_message("invalid_name").contains("name is not valid"));
    assert!(refusal_message("invalid_expiry").contains("expiry is not valid"));
    assert!(refusal_message("local_only").contains("local socket"));
    let nl = refusal_message("not_listening");
    assert!(nl.contains("not listening") && nl.contains("--listen <addr:port>"));
    assert_eq!(
        refusal_message("tls_identity_unavailable: disk full"),
        "the daemon has no TLS identity to pair with: disk full"
    );
    assert_eq!(
        refusal_message("tls_identity_unavailable"),
        "the daemon has no TLS identity to pair with"
    );
    assert_eq!(
        refusal_message("something_else: odd"),
        "something_else: odd"
    );
}

#[test]
fn not_running_names_the_endpoint_inputs() {
    let m = connect_error_message(&ConnectError::NotRunning, "x.y", Path::new("some-dir"));
    assert!(m.contains("no daemon found"), "{m}");
    assert!(m.contains("x.y") && m.contains("some-dir"), "{m}");
    let nf = ConnectError::Io(std::io::ErrorKind::NotFound.into());
    assert!(connect_error_message(&nf, "x.y", Path::new("d")).contains("no daemon found"));
}

#[test]
fn version_mismatch_is_explained() {
    let e = ConnectError::VersionMismatch {
        client: 13,
        daemon: 12,
        message: String::new(),
    };
    let m = connect_error_message(&e, "x", Path::new("d"));
    assert!(m.contains("different versions"), "{m}");
}
