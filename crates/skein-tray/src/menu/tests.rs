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
