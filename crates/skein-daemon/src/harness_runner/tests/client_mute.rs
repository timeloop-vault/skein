//! The induced-output mute through the real link: it is per socket
//! connection, and a closed connection drops its own (#983).

use super::*;
use crate::dispatch::Dispatcher;
use crate::transport::{DaemonLink, InProcessLink};
use skein_proto::Request;
use skein_proto::request::PhaseRequest;

fn rig() -> (Fx, InProcessLink) {
    let fx = Fx::new();
    fx.daemon.phase.spawned("h1", "r1", false);
    let link = InProcessLink::new(Arc::new(Dispatcher::from_daemon(&fx.daemon)));
    (fx, link)
}

fn mute(link: &InProcessLink, client: u64) {
    let request = Request::Phase(PhaseRequest::Input {
        harness_id: "h1".into(),
        input: json!({"kind": "muteInducedOutput"}),
    });
    link.request_now_from(client, request, None).unwrap();
}

/// Whether PTY output now counts as activity (is not muted).
fn output_counts(fx: &Fx) -> bool {
    fx.daemon.phase.record_output("h1", "redraw");
    fx.daemon.phase.get("h1").unwrap().last_output_at.is_some()
}

#[test]
fn closing_the_muting_connection_makes_output_count_again() {
    let (fx, link) = rig();
    mute(&link, 1);
    link.client_closed(1);
    assert!(output_counts(&fx));
}

#[test]
fn closing_one_of_two_muting_connections_keeps_the_mute() {
    let (fx, link) = rig();
    mute(&link, 1);
    mute(&link, 2);
    link.client_closed(1);
    assert!(!output_counts(&fx));
    link.client_closed(2);
    assert!(output_counts(&fx));
}
