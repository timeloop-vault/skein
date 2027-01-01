use skein_proto::accept::{AcceptState, AcceptStatus};
use skein_proto::harness_kind::HarnessKind;

use super::*;

fn h(id: &str, room: &str, name: &str) -> RunningHarness {
    RunningHarness {
        harness_id: id.into(),
        room_id: "r".into(),
        room_name: room.into(),
        harness_name: name.into(),
        kind: HarnessKind::Claude,
    }
}

fn state(running: Option<Vec<RunningHarness>>, notice: Option<&str>) -> TrayState {
    TrayState {
        label: "Skein (local)".into(),
        running,
        notice: notice.map(Into::into),
        accept: None,
    }
}

fn label(s: &str) -> Entry {
    Entry::Label(s.into())
}

fn expected(count: &str, notice: Option<&str>, sub: Vec<Entry>) -> Vec<Entry> {
    let mut m = vec![label("Skein (local)"), Entry::Separator, label(count)];
    if let Some(n) = notice {
        m.push(label(n));
    }
    m.push(Entry::Item {
        action: Action::OpenSkein,
        text: "Open Skein".into(),
    });
    m.push(Entry::Separator);
    m.push(Entry::Submenu {
        text: "Stop Skein daemon".into(),
        entries: sub,
    });
    m
}

fn stop(text: &str) -> Entry {
    Entry::Item {
        action: Action::StopDaemon,
        text: text.into(),
    }
}

#[test]
fn not_connected_yet() {
    let s = state(None, None);
    assert_eq!(
        build(&s),
        expected("Connecting…", None, vec![stop("Stop daemon")])
    );
    assert_eq!(tooltip(&s), "Skein (local): Connecting…");
}

#[test]
fn nothing_running() {
    let s = state(Some(vec![]), None);
    assert_eq!(
        build(&s),
        expected("No harnesses running", None, vec![stop("Stop daemon")])
    );
    assert_eq!(tooltip(&s), "Skein (local): No harnesses running");
}

#[test]
fn one_harness() {
    let s = state(Some(vec![h("a", "skein", "claude")]), None);
    assert_eq!(
        build(&s),
        expected(
            "1 harness running",
            None,
            vec![
                label("skein · claude"),
                Entry::Separator,
                stop("Stop daemon and 1 harness"),
            ]
        )
    );
    assert_eq!(tooltip(&s), "Skein (local): 1 harness running");
}

#[test]
fn three_harnesses_keep_their_order() {
    let s = state(
        Some(vec![
            h("a", "skein", "claude"),
            h("b", "docs", "opencode"),
            h("c", "zed", "shell"),
        ]),
        None,
    );
    assert_eq!(
        build(&s),
        expected(
            "3 harnesses running",
            None,
            vec![
                label("skein · claude"),
                label("docs · opencode"),
                label("zed · shell"),
                Entry::Separator,
                stop("Stop daemon and 3 harnesses"),
            ]
        )
    );
    assert_eq!(tooltip(&s), "Skein (local): 3 harnesses running");
}

#[test]
fn empty_names_fall_back() {
    let s = state(
        Some(vec![
            h("id-1", "", ""),
            h("id-2", "room", ""),
            h("id-3", "", "tab"),
        ]),
        None,
    );
    let Entry::Submenu { entries, .. } = &build(&s)[5] else {
        panic!("no submenu");
    };
    assert_eq!(entries[..3], [label("id-1"), label("room"), label("tab")]);
}

#[test]
fn a_notice_follows_the_count() {
    let s = state(Some(vec![]), Some("Stop refused"));
    assert_eq!(
        build(&s),
        expected(
            "No harnesses running",
            Some("Stop refused"),
            vec![stop("Stop daemon")]
        )
    );
}

#[test]
fn action_ids_round_trip() {
    for a in [Action::OpenSkein, Action::StopDaemon] {
        assert_eq!(Action::from_id(a.as_id()), Some(a));
    }
    assert_eq!(Action::from_id("nope"), None);
    assert_ne!(Action::OpenSkein.as_id(), Action::StopDaemon.as_id());
}

fn accepting(state: AcceptState, address: &str, connected_devices: u32) -> AcceptStatus {
    AcceptStatus {
        enabled: state != AcceptState::Off,
        address: Some(address.into()),
        port: 7443,
        workspace_root: None,
        state,
        listening: (state == AcceptState::Listening).then(|| format!("{address}:7443")),
        error: None,
        workspace_root_error: None,
        set_by_start_command: false,
        workspace_root_set_by_start_command: false,
        unsupported: None,
        connected_devices,
        app_connected: false,
    }
}

fn with_accept(accept: AcceptStatus) -> TrayState {
    TrayState {
        accept: Some(accept),
        ..state(Some(vec![]), Some("Stop refused"))
    }
}

fn assert_line(accept: AcceptStatus, line: &str) {
    let s = with_accept(accept);
    let menu = build(&s);
    assert_eq!(menu[2], label("No harnesses running"));
    assert_eq!(menu[3], label(line));
    assert_eq!(menu[4], label("Stop refused"));
    assert_eq!(
        tooltip(&s),
        format!("Skein (local): No harnesses running\n{line}")
    );
}

#[test]
fn listening_names_the_address_and_the_devices() {
    for (devices, text) in [
        (0, "no devices connected"),
        (1, "1 device connected"),
        (3, "3 devices connected"),
    ] {
        assert_line(
            accepting(AcceptState::Listening, "10.0.0.2", devices),
            &format!("Accepting connections on 10.0.0.2:7443, {text}"),
        );
    }
}

#[test]
fn retrying_names_the_address_it_waits_for() {
    assert_line(
        accepting(AcceptState::Retrying, "10.0.0.2", 0),
        "Waiting to accept connections on 10.0.0.2:7443",
    );
    assert_line(
        accepting(AcceptState::Retrying, "fd00::2", 0),
        "Waiting to accept connections on [fd00::2]:7443",
    );
}

#[test]
fn off_adds_no_line() {
    let s = with_accept(accepting(AcceptState::Off, "10.0.0.2", 0));
    let unknown = state(Some(vec![]), Some("Stop refused"));
    assert_eq!(build(&s), build(&unknown));
    assert_eq!(tooltip(&s), tooltip(&unknown));
}
