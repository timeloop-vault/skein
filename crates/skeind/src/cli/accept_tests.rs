use super::*;

fn status(state: AcceptState) -> AcceptStatus {
    AcceptStatus {
        enabled: state != AcceptState::Off,
        address: Some("100.64.0.5".into()),
        port: 7443,
        workspace_root: Some("/ws".into()),
        state,
        listening: (state == AcceptState::Listening).then(|| "100.64.0.5:7443".into()),
        error: None,
        workspace_root_error: None,
        set_by_start_command: false,
        workspace_root_set_by_start_command: false,
        unsupported: None,
        connected_devices: 0,
        app_connected: false,
    }
}

#[test]
fn a_listening_status() {
    assert_eq!(
        status_text(&status(AcceptState::Listening)),
        "connections: on, listening on 100.64.0.5:7443\n\
         workspace root: /ws\n\
         connected devices: 0"
    );
}

#[test]
fn a_retrying_status_says_why_once() {
    let mut s = status(AcceptState::Retrying);
    s.error = Some("address not available".into());
    let text = status_text(&s);
    assert!(
        text.starts_with(
            "connections: on, waiting for 100.64.0.5:7443: address not available, retrying\n"
        ),
        "{text}"
    );
    assert_eq!(text.matches("address not available").count(), 1);
}

#[test]
fn an_off_status_with_nothing_set() {
    let mut s = status(AcceptState::Off);
    s.address = None;
    s.workspace_root = None;
    s.error = Some("cannot read accept.json".into());
    assert_eq!(
        status_text(&s),
        "connections: off\n\
         workspace root: none; remote devices cannot create rooms without one\n\
         connected devices: 0\n\
         error: cannot read accept.json"
    );
}

#[test]
fn the_extra_lines_are_shown_when_present() {
    let mut s = status(AcceptState::Listening);
    s.set_by_start_command = true;
    s.workspace_root_set_by_start_command = true;
    s.workspace_root_error = Some("no such folder".into());
    s.unsupported = Some("data_dir_not_private".into());
    s.connected_devices = 2;
    let text = status_text(&s);
    for want in [
        "set by the start command (--listen)",
        "/ws (set by the start command, --workspace-root)",
        "connected devices: 2",
        "workspace root error: no such folder",
        "data folder can be reached by other accounts",
    ] {
        assert!(text.contains(want), "{want}: {text}");
    }
}

#[test]
fn only_an_unspecified_address_that_is_on_warns() {
    let mut s = status(AcceptState::Listening);
    assert_eq!(exposure_warning(&s), None);
    for address in ["0.0.0.0", "::", "::ffff:0.0.0.0"] {
        s.address = Some(address.into());
        let warning = exposure_warning(&s).unwrap();
        assert!(warning.contains("every network"), "{warning}");
    }
    s.state = AcceptState::Off;
    assert_eq!(exposure_warning(&s), None);
}

#[test]
fn an_ipv6_endpoint_is_bracketed() {
    assert_eq!(endpoint("::1", 7443), "[::1]:7443");
}

#[test]
fn off_names_the_connected_devices_only() {
    let entry = |name: &str, connections| DeviceEntry {
        id: name.into(),
        name: name.into(),
        created_ms: 0,
        last_used_ms: None,
        expires_ms: None,
        revoked_ms: None,
        own: false,
        connections,
        kind: None,
    };
    let devices = [entry("phone", 2), entry("old", 0), entry("laptop", 1)];
    assert_eq!(
        off_text(Some(&devices)),
        "connections are off; pairings are kept\ndisconnected: phone, laptop"
    );
    assert!(off_text(Some(&devices[1..2])).ends_with("no paired device was connected"));
    assert!(off_text(None).ends_with("could not be read"));
}

#[test]
fn off_that_could_not_be_saved_says_closed_now_and_on_again_later() {
    assert_eq!(
        off_refusal("save_failed: disk full", Some(&[])),
        "connections are closed now, but the change could not be saved: disk full\n\
         skeind may accept connections again at its next start, if the stored \
         setting is still on, unless `skeind accept off` succeeds\n\
         no paired device was connected"
    );
    // Any other refusal is worded as usual.
    assert!(off_refusal("set_by_start_command", None).contains("start command"));
}
