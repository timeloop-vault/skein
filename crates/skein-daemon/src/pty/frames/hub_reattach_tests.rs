//! The re-attach rule of the hub (#886): a sink naming its client replaces
//! that client's earlier views and is refused when a later one is attached.

use std::sync::{Arc, Weak};

use super::test_support::{Fx, Rec};
use crate::pty::PtyEvent;
use crate::stream_sink::{ClientView, StreamSink};

/// A recording sink that can name a client and shows when it is dropped.
struct Cv {
    rec: Rec,
    view: Option<ClientView>,
    _token: Arc<()>,
}

impl StreamSink<PtyEvent> for Cv {
    fn send(&self, item: PtyEvent) -> Result<(), String> {
        self.rec.send(item)
    }

    fn client_view(&self) -> Option<ClientView> {
        self.view
    }
}

/// What a test keeps of an attached sink.
struct Probe {
    id: u64,
    rec: Rec,
    alive: Weak<()>,
}

impl Probe {
    fn dropped(&self) -> bool {
        self.alive.strong_count() == 0
    }
}

fn attach(fx: &Fx, view: Option<(u64, u64)>, size: Option<(u16, u16)>) -> Probe {
    let rec = Rec::default();
    let token = Arc::new(());
    let alive = Arc::downgrade(&token);
    let sink = Cv {
        rec: rec.clone(),
        view: view.map(|(client, order)| ClientView { client, order }),
        _token: token,
    };
    let (_, id) = fx.hub.attach(Box::new(sink), size);
    Probe { id, rec, alive }
}

#[test]
fn a_later_attach_from_the_same_client_replaces_the_earlier_one() {
    let fx = Fx::new();
    let first = attach(&fx, Some((1, 1)), None);
    let second = attach(&fx, Some((1, 2)), None);
    assert_eq!(fx.hub.viewer_count(), 1);
    assert!(first.dropped());
    assert!(!second.dropped());
    assert_eq!(fx.hub.latest_viewer(), Some(second.id));
}

#[test]
fn a_replaced_owner_hands_the_size_to_the_newcomer() {
    let fx = Fx::new();
    let first = attach(&fx, Some((1, 1)), Some((30, 100)));
    assert_eq!(fx.hub.size_owner(), Some(first.id));
    assert_eq!(fx.hub.grid_size(), (30, 100));
    let second = attach(&fx, Some((1, 2)), Some((40, 120)));
    assert_eq!(fx.hub.viewer_count(), 1);
    assert_eq!(fx.hub.size_owner(), Some(second.id));
    assert_eq!(fx.hub.grid_size(), (40, 120));
    assert_eq!(second.rec.grids(), ["40x120"]);
}

#[test]
fn an_older_request_arriving_late_is_not_added() {
    let fx = Fx::new();
    let attached = attach(&fx, Some((1, 5)), None);
    let late = attach(&fx, Some((1, 4)), None);
    assert_eq!(fx.hub.viewer_count(), 1);
    assert!(late.dropped());
    assert!(!attached.dropped());
    assert_ne!(late.id, attached.id);
    assert!(late.rec.events().is_empty(), "it got nothing");
    assert!(!fx.hub.detach_if(late.id));
    assert_eq!(fx.hub.viewer_count(), 1);
    assert_eq!(fx.hub.latest_viewer(), Some(attached.id));
}

#[test]
fn different_clients_both_stay_whatever_their_orders() {
    let fx = Fx::new();
    let a = attach(&fx, Some((1, 9)), None);
    let b = attach(&fx, Some((2, 1)), None);
    assert_eq!(fx.hub.viewer_count(), 2);
    assert!(!a.dropped() && !b.dropped());
    let c = attach(&fx, Some((3, 100)), None);
    assert_eq!(fx.hub.viewer_count(), 3);
    assert!(!c.dropped());
}

#[test]
fn sinks_without_a_client_view_never_evict_or_get_evicted() {
    let fx = Fx::new();
    let a = attach(&fx, None, None);
    let b = attach(&fx, None, None);
    assert_eq!(fx.hub.viewer_count(), 2);
    let named = attach(&fx, Some((1, 1)), None);
    assert_eq!(fx.hub.viewer_count(), 3);
    let newer = attach(&fx, Some((1, 2)), None);
    // Only the named one was replaced; the anonymous two are untouched.
    assert_eq!(fx.hub.viewer_count(), 3);
    assert!(named.dropped());
    assert!(!a.dropped() && !b.dropped() && !newer.dropped());
    let late = attach(&fx, None, None);
    assert_eq!(fx.hub.viewer_count(), 4);
    assert!(!late.dropped());
}

#[test]
fn three_views_of_one_client_attached_out_of_order() {
    let fx = Fx::new();
    let one = attach(&fx, Some((1, 1)), None);
    let three = attach(&fx, Some((1, 3)), None);
    assert_eq!(fx.hub.viewer_count(), 1);
    assert!(one.dropped());
    assert_eq!(fx.hub.latest_viewer(), Some(three.id));
    let two = attach(&fx, Some((1, 2)), None);
    assert!(two.dropped());
    assert!(!three.dropped());
    assert_eq!(fx.hub.viewer_count(), 1);
    assert_eq!(fx.hub.latest_viewer(), Some(three.id));
}

#[test]
fn another_clients_owner_keeps_the_size_when_a_client_replaces_itself() {
    let fx = Fx::new();
    let owner = attach(&fx, Some((9, 1)), Some((30, 100)));
    let first = attach(&fx, Some((1, 1)), Some((40, 120)));
    assert_eq!(fx.hub.size_owner(), Some(owner.id));
    let second = attach(&fx, Some((1, 2)), Some((50, 150)));
    assert!(first.dropped());
    assert_eq!(fx.hub.viewer_count(), 2);
    assert_eq!(fx.hub.size_owner(), Some(owner.id));
    assert_eq!(fx.hub.grid_size(), (30, 100));
    assert_eq!(second.rec.grids(), ["30x100"]);
}
