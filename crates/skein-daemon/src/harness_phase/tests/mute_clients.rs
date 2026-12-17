//! The induced-output mute is kept per client (#983): two clients' inputs
//! combine, and a closed connection ends only its own window.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use crate::harness_phase::client_input::ClientPhaseInput;
use crate::harness_phase::machine::PhaseMachine;
use crate::harness_phase::service::PhaseService;
use crate::harness_phase::types::ActivityPhase;

const T0: i64 = 1_000_000;
const ONE: Option<u64> = Some(1);
const TWO: Option<u64> = Some(2);

struct Rig {
    svc: Arc<PhaseService>,
    now: Arc<AtomicI64>,
}

impl Rig {
    fn new() -> Self {
        let now = Arc::new(AtomicI64::new(T0));
        let c = Arc::clone(&now);
        let svc = PhaseService::test_with_clock(Arc::new(move || c.load(Ordering::SeqCst)));
        svc.spawned("h", "room-1", false);
        Self { svc, now }
    }

    fn at(&self, offset: i64) {
        self.now.store(T0 + offset, Ordering::SeqCst);
    }

    fn mute(&self, client: Option<u64>) {
        self.svc
            .client_input("h", client, ClientPhaseInput::MuteInducedOutput);
    }

    fn key(&self, client: Option<u64>, data: &str) {
        self.svc.client_input(
            "h",
            client,
            ClientPhaseInput::Input {
                data: data.into(),
                empty_composer: false,
            },
        );
    }

    /// Whether output now counted (not muted).
    fn output_counts(&self) -> bool {
        self.svc.record_output("h", "redraw");
        self.svc.get("h").unwrap().last_output_at.is_some()
    }
}

#[test]
fn a_keystroke_counts_from_any_client() {
    for client in [ONE, TWO] {
        let r = Rig::new();
        r.svc.claude_permission_hook("h", Some("Bash"), None, None);
        assert_eq!(r.svc.get("h").unwrap().phase, ActivityPhase::Permission);
        r.key(client, "\r");
        assert_eq!(
            r.svc.get("h").unwrap().phase,
            ActivityPhase::Running,
            "client {client:?}"
        );
    }
    for client in [ONE, TWO] {
        let r = Rig::new();
        r.key(client, "a");
        assert!(r.svc.get("h").unwrap().has_user_input, "client {client:?}");
    }
}

#[test]
fn the_mute_holds_while_any_clients_window_is_live() {
    let r = Rig::new();
    r.at(0);
    r.mute(ONE);
    r.at(400);
    r.mute(TWO);
    r.at(500);
    r.svc.client_disconnected(2);
    r.at(600);
    assert!(!r.output_counts(), "client 1's window runs to 800");
    r.at(900);
    assert!(r.output_counts());
}

#[test]
fn the_mute_ends_when_the_muting_client_disconnects() {
    let r = Rig::new();
    r.at(0);
    r.mute(ONE);
    r.at(100);
    r.svc.client_disconnected(1);
    r.at(200);
    assert!(r.output_counts());
    assert_eq!(r.svc.get("h").unwrap().phase, ActivityPhase::Running);
}

#[test]
fn dropping_a_client_that_muted_nothing_is_a_no_op() {
    let r = Rig::new();
    r.at(0);
    r.mute(ONE);
    r.at(100);
    r.svc.client_disconnected(2);
    r.at(200);
    assert!(!r.output_counts(), "client 1's window is untouched");
}

#[test]
fn a_connectionless_mute_is_not_dropped_but_expires() {
    let r = Rig::new();
    r.at(0);
    r.mute(None);
    r.svc.client_disconnected(1);
    r.at(200);
    assert!(!r.output_counts());
    r.at(900);
    assert!(r.output_counts());
}

#[test]
fn expired_windows_are_pruned_and_dropped_clients_leave_no_entry() {
    let mut m = PhaseMachine::default();
    m.mute_induced_output("h", ONE, 0);
    m.mute_induced_output("h", TWO, 1_000);
    assert_eq!(m.mute_until["h"].len(), 1, "client 1's expired window went");
    m.drop_client(2, 1_000);
    assert!(!m.mute_until.contains_key("h"));
}

#[test]
fn a_disconnect_prunes_every_expired_window_but_keeps_live_ones() {
    let mut m = PhaseMachine::default();
    m.mute_induced_output("a", ONE, 0);
    m.mute_induced_output("a", TWO, 0);
    m.mute_induced_output("b", Some(3), 0);
    m.drop_client(9, 900);
    assert!(m.mute_until.is_empty(), "all three windows had expired");

    let mut m = PhaseMachine::default();
    m.mute_induced_output("a", ONE, 0);
    m.mute_induced_output("a", TWO, 500);
    m.drop_client(1, 900);
    assert_eq!(m.mute_until["a"].len(), 1);
    assert!(m.mute_until["a"].contains_key(&TWO), "client 2 is live");
    m.drop_client(9, 1_000);
    assert!(m.mute_until["a"].contains_key(&TWO), "still live at 1000");
}
