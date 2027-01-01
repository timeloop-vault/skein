use std::path::Path;

use skein_proto::accept::AcceptState;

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
        kind: None,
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
    for h in ["NAME", "KIND", "CREATED", "LAST USED", "EXPIRES", "STATE"] {
        assert!(lines[0].contains(h), "{table}");
    }
    assert!(lines[1].contains("2024-02-29 00:00"), "{table}");
    assert!(lines[1].contains("  -  "), "absent values show -: {table}");
    assert!(lines[2].contains("1970-01-01 00:01"), "{table}");
    assert!(lines[2].ends_with("revoked"), "{table}");
    // Every column starts at the same offset on every row.
    for col in ["NAME", "KIND", "CREATED", "LAST USED", "EXPIRES", "STATE"] {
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

fn peer(id: &str, direction: PeerDirection, state: PeerLinkState) -> PeerEntry {
    PeerEntry {
        daemon_id: id.into(),
        label: "box".into(),
        direction,
        credential_id: None,
        minted_by_device_id: None,
        state,
        reason: None,
        rooms_allowed: false,
        changed_ms: 0,
    }
}

#[test]
fn empty_peer_list_text() {
    assert_eq!(peers_table(&[]), "no linked peers");
}

#[test]
fn peers_table_shows_every_column() {
    let a = peer("d-1", PeerDirection::Dialed, PeerLinkState::Live);
    let mut b = peer(
        "daemon-two",
        PeerDirection::Accepted,
        PeerLinkState::Refused,
    );
    b.label = "a rather long label".into();
    b.reason = Some("revoked".into());
    b.rooms_allowed = true;
    b.changed_ms = 1_709_164_800_000;
    let table = peers_table(&[a, b]);
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 3, "{table}");
    assert!(lines[0].starts_with("DAEMON ID"), "{table}");
    for col in ["LABEL", "DIRECTION", "STATE", "ROOMS", "CHANGED"] {
        let at = lines[0].find(col).unwrap();
        assert!(
            lines[1..]
                .iter()
                .all(|l| l.chars().nth(at - 1) == Some(' ') && l.chars().nth(at) != Some(' ')),
            "column {col} is misaligned:\n{table}"
        );
    }
    for cell in ["dialed", "  live  ", "  off  "] {
        assert!(lines[1].contains(cell), "{cell}: {table}");
    }
    for cell in [
        "accepted",
        "refused (revoked)",
        "  on  ",
        "2024-02-29 00:00",
    ] {
        assert!(lines[2].contains(cell), "{cell}: {table}");
    }
    assert!(!table.ends_with('\n'));
}

#[test]
fn peers_table_lists_one_daemon_on_a_live_and_a_revoked_row() {
    let mut live = peer("d-1", PeerDirection::Accepted, PeerLinkState::Live);
    live.rooms_allowed = true;
    let mut old = peer("d-1", PeerDirection::Accepted, PeerLinkState::Refused);
    old.reason = Some("revoked".into());
    let table = peers_table(&[live, old]);
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 3, "{table}");
    assert!(lines[1].starts_with("d-1 ") && lines[2].starts_with("d-1 "));
    let at = lines[0].find("ROOMS").unwrap();
    assert!(lines[1][..at].contains("live") && lines[1][at..].starts_with("on "));
    assert!(lines[2][..at].contains("refused (revoked)") && lines[2][at..].starts_with("off "));
}

#[test]
fn peers_table_shows_dialed_links_in_every_state() {
    let states = [
        (PeerLinkState::Connecting, None, "connecting"),
        (PeerLinkState::Live, None, "live"),
        (PeerLinkState::Offline, None, "offline"),
        (PeerLinkState::Paused, None, "paused"),
        (PeerLinkState::Incompatible, None, "incompatible"),
        (
            PeerLinkState::Refused,
            Some("key_mismatch"),
            "refused (key_mismatch)",
        ),
    ];
    for (state, reason, shown) in states {
        let mut p = peer("d-1", PeerDirection::Dialed, state);
        p.reason = reason.map(str::to_owned);
        p.changed_ms = 1_709_164_800_000;
        let table = peers_table(&[p]);
        let row = table.lines().nth(1).unwrap();
        let cells: Vec<&str> = row
            .split("  ")
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .collect();
        assert_eq!(
            cells,
            ["d-1", "box", "dialed", shown, "off", "2024-02-29 00:00"]
        );
    }
}

#[test]
fn a_dialed_link_without_a_time_shows_a_dash() {
    let mut p = peer("d-1", PeerDirection::Dialed, PeerLinkState::Refused);
    p.reason = Some("bad_peer_file".into());
    let table = peers_table(&[p]);
    assert!(table.lines().nth(1).unwrap().ends_with("  -"), "{table}");
}

#[test]
fn rooms_set_text() {
    assert_eq!(rooms_set("d-1", true), "rooms on for d-1");
    assert_eq!(rooms_set("d-1", false), "rooms off for d-1");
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
    let unknown = refusal_message("unknown_daemon");
    assert!(unknown.contains("no peer with that id is linked here"));
    assert!(unknown.contains("`skeind peers`"));
    assert!(refusal_message("invalid_id").contains("daemon id is not valid"));
    assert!(refusal_message("invalid_name").contains("name is not valid"));
    assert!(refusal_message("invalid_expiry").contains("expiry is not valid"));
    assert!(refusal_message("local_only").contains("local socket"));
    let nl = refusal_message("not_listening");
    assert!(nl.contains("not listening") && nl.contains("--listen <addr:port>"));
    assert!(nl.contains("`skeind accept on`"));
    let none = refusal_message("address_required");
    assert!(none.contains("--address") && none.contains("VPN"), "{none}");
    for code in [
        "invalid_address",
        "invalid_port",
        "set_by_start_command",
        "data_dir_not_private",
    ] {
        assert!(!refusal_message(code).contains('_'), "{code}");
    }
    assert_eq!(
        refusal_message("invalid_workspace_root: not a folder"),
        "the workspace root cannot be used: not a folder"
    );
    assert_eq!(
        refusal_message("superseded"),
        "a newer change was started meanwhile; nothing was changed by this one"
    );
    assert_eq!(
        refusal_message("save_failed: disk full"),
        "the daemon could not save the setting: disk full"
    );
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
fn a_data_folder_refusal_says_what_to_do_after_fixing_it() {
    assert_eq!(
        refusal_message("data_dir_not_private"),
        "skeind will not accept connections: its data folder can be reached by other \
         accounts on this computer; only your account, SYSTEM and Administrators may \
         have access. After fixing the folder, run `skeind accept on` again; a skeind \
         started with --listen must be restarted."
    );
}

#[test]
fn pair_says_to_restart_only_when_the_listen_address_was_refused() {
    let status = |by_start: bool, refused: bool| AcceptStatus {
        enabled: false,
        address: Some("127.0.0.1".to_owned()),
        port: 7443,
        workspace_root: None,
        state: AcceptState::Off,
        listening: None,
        error: None,
        workspace_root_error: None,
        set_by_start_command: by_start,
        workspace_root_set_by_start_command: false,
        unsupported: refused.then(|| "data_dir_not_private".to_owned()),
        connected_devices: 0,
        app_connected: false,
    };
    for (by_start, refused) in [(false, false), (true, false), (false, true)] {
        assert_eq!(
            pair_refused_start_message(&status(by_start, refused)),
            None,
            "{by_start} {refused}"
        );
    }
    let text = pair_refused_start_message(&status(true, true)).expect("a message");
    assert!(text.contains("restart skeind"), "{text}");
    assert!(!text.contains("accept on"), "{text}");
}

#[test]
fn a_peer_revoke_names_the_missing_credential() {
    let unknown = peer_revoke_refusal_message("unknown_daemon");
    assert!(unknown.contains("no credential for that peer is accepted here"));
    assert!(unknown.contains("`skeind peers`"));
    assert_eq!(
        peer_revoke_refusal_message("invalid_id"),
        refusal_message("invalid_id")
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
