//! Statuses and lists are built from JSON, so a new wire field does not break
//! these.

use serde_json::{Value, json};

use super::*;

fn status(state: &str, app: bool) -> AcceptStatus {
    serde_json::from_value(json!({
        "enabled": state != "off", "address": "10.0.0.2", "port": 7443, "state": state,
        "setByStartCommand": false, "workspaceRootSetByStartCommand": false,
        "connectedDevices": 0, "appConnected": app,
    }))
    .unwrap()
}

fn list(ids: &[&str]) -> DeviceList {
    let devices: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({"id": id, "name": format!("name-{id}"), "createdMs": 1,
                "own": false, "connections": 0})
        })
        .collect();
    serde_json::from_value(json!({ "devices": devices })).unwrap()
}

/// One poll as the session does it: the list only when wanted.
fn poll(watch: &mut Watch, state: &str, app: bool, ids: &[&str]) -> Vec<String> {
    let status = status(state, app);
    let devices = watch.wants_devices(&status).then(|| list(ids));
    watch
        .observe(&status, devices.as_ref())
        .into_iter()
        .map(|n| n.body)
        .collect()
}

const ON: &str = "Other computers can connect to this one on 10.0.0.2:7443.";

fn can_log_in(id: &str) -> String {
    format!("name-{id} can now log in to this computer as you.")
}

const NONE: [String; 0] = [];

#[test]
fn the_first_read_is_a_baseline() {
    let mut w = Watch::default();
    assert_eq!(poll(&mut w, "listening", false, &["a"]), NONE);
    assert_eq!(poll(&mut w, "listening", false, &["a"]), NONE);
}

#[test]
fn turning_on_is_one_notice_and_retrying_is_none() {
    let mut w = Watch::default();
    assert_eq!(poll(&mut w, "off", false, &[]), NONE);
    assert_eq!(poll(&mut w, "retrying", false, &[]), [ON]);
    assert_eq!(poll(&mut w, "listening", false, &[]), NONE);
    assert_eq!(poll(&mut w, "retrying", false, &[]), NONE);
}

#[test]
fn only_a_new_unrevoked_id_is_announced_once() {
    let mut w = Watch::default();
    poll(&mut w, "listening", false, &["a"]);
    assert_eq!(
        poll(&mut w, "listening", false, &["a", "b"]),
        [can_log_in("b")]
    );
    assert_eq!(poll(&mut w, "listening", false, &["a", "b"]), NONE);
    let mut revoked = list(&["c"]);
    revoked.devices[0].revoked_ms = Some(2);
    let got = w.observe(&status("listening", false), Some(&revoked));
    assert_eq!(got, Vec::new());
}

#[test]
fn devices_paired_before_a_turn_on_are_not_announced() {
    let mut w = Watch::default();
    assert_eq!(poll(&mut w, "off", false, &["a"]), NONE);
    // The list is not read again while off.
    assert!(!w.wants_devices(&status("off", false)));
    assert_eq!(
        poll(&mut w, "listening", false, &["a", "b"]),
        [ON.to_owned(), can_log_in("b")]
    );
    poll(&mut w, "off", false, &[]);
    assert_eq!(poll(&mut w, "listening", false, &["a", "b"]), [ON]);
}

#[test]
fn a_failed_list_read_keeps_the_baseline_for_later() {
    let mut w = Watch::default();
    assert_eq!(w.observe(&status("off", false), None), Vec::new());
    assert!(w.wants_devices(&status("off", false)));
    let on = w.observe(&status("listening", false), None);
    assert_eq!(on.len(), 1);
    assert_eq!(poll(&mut w, "listening", false, &["a"]), NONE);
}

#[test]
fn silent_only_with_the_app_there_before_and_now() {
    for (before, now, sent) in [
        (true, true, false),
        (true, false, true),
        (false, true, true),
        (false, false, true),
    ] {
        let mut w = Watch::default();
        poll(&mut w, "off", before, &[]);
        let got = poll(&mut w, "listening", now, &["a"]);
        assert_eq!(got.contains(&ON.to_owned()), sent, "{before} {now}");

        let mut w = Watch::default();
        poll(&mut w, "listening", before, &[]);
        let got = poll(&mut w, "listening", now, &["a"]);
        assert_eq!(!got.is_empty(), sent, "{before} {now}");
        // Silent or not, the baseline has moved.
        assert_eq!(poll(&mut w, "listening", false, &["a"]), NONE);
    }
}

#[test]
fn an_app_gone_while_the_list_failed_still_counts() {
    let mut w = Watch::default();
    poll(&mut w, "listening", true, &[]);
    w.observe(&status("listening", false), None);
    assert_eq!(poll(&mut w, "listening", true, &["a"]), [can_log_in("a")]);
}

#[test]
fn the_endpoint_brackets_ipv6_and_falls_back() {
    let mut s = status("listening", false);
    s.address = Some("fd00::1".into());
    assert_eq!(endpoint(&s), "[fd00::1]:7443");
    s.address = None;
    assert_eq!(endpoint(&s), "port 7443");
    s.listening = Some("0.0.0.0:7443".into());
    assert_eq!(endpoint(&s), "0.0.0.0:7443");
}

#[test]
fn a_device_name_is_cleaned_and_bounded() {
    assert_eq!(device_name(" a\nb\u{202e}c\u{2028}\u{feff} "), "abc");
    assert_eq!(device_name("\u{200b}\u{7} "), "An unnamed device");
    assert_eq!(
        device_name("a\u{fdd0}b\u{fdef}c\u{fffe}d\u{ffff}e\u{1fffe}f\u{10ffff}"),
        "abcdef"
    );
    assert_eq!(
        device_name("\u{fdcf}\u{fdf0}\u{fffd}"),
        "\u{fdcf}\u{fdf0}\u{fffd}"
    );
    assert_eq!(
        device_name(&"é".repeat(100)).chars().count(),
        DEVICE_NAME_MAX
    );
}
