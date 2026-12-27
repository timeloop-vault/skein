//! Announcing changes to peer credentials (#1109). Called after the db write
//! has committed and with no lock of `Devices` or the db held. The payload
//! names the peer daemon and the stored label, never a token.

use skein_proto::peers::{PEERS_CHANGED_EVENT, PeerChange, PeersChanged};

use super::Devices;
use crate::client_router::LiveHook;
use crate::db::PeerRef;
use crate::event_sink::{SharedEventSink, emit};

impl Devices {
    /// Where to announce changes; shared by every clone. Only the first call
    /// takes effect.
    pub fn set_event_sink(&self, sink: SharedEventSink) {
        if self.events.set(sink).is_err() {
            tracing::error!("devices: the event sink was already set");
        }
    }

    /// Sets the hook told of each revoked credential's daemon, with no lock
    /// held; shared by every clone. A mint that replaces one tells nothing.
    /// Only the first call takes effect.
    pub fn set_unlinked_hook(&self, hook: LiveHook) {
        let _ = self.unlinked.set(hook);
    }

    /// Announces the revoked credentials and tells the hook.
    pub(super) fn revoked(&self, peers: &[PeerRef]) {
        self.announce_each(peers, PeerChange::Revoked);
        if let Some(hook) = self.unlinked.get() {
            for peer in peers {
                hook(&peer.peer_daemon_id);
            }
        }
    }

    /// One event. A failure is logged and never fails the command.
    pub(super) fn announce(&self, daemon_id: &str, label: &str, change: PeerChange) {
        let Some(sink) = self.events.get() else {
            return;
        };
        let payload = PeersChanged {
            daemon_id: daemon_id.to_owned(),
            label: label.to_owned(),
            change,
            state: None,
            reason: None,
        };
        if let Err(e) = emit(sink.as_ref(), PEERS_CHANGED_EVENT, &payload) {
            tracing::warn!(error = %e, ?change, "peers-changed was not delivered");
        }
    }

    /// One event per credential.
    pub(super) fn announce_each(&self, peers: &[PeerRef], change: PeerChange) {
        for peer in peers {
            self.announce(&peer.peer_daemon_id, &peer.name, change);
        }
    }
}
