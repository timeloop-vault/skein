//! The live connections of each peer credential (#1108). A connection is
//! **pending** from the `/ws` upgrade until its hello is accepted, then
//! **active**: at most one per credential, a newly activated one replaces the
//! older (devices instead refuse past a cap). Pending ones replace nothing and
//! are capped. One mutex over the whole state.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::watch;

use super::connections::{fire, fired};
use super::{CloseReason, RegisterRefusal};

/// Connections of one credential that may be waiting for their hello.
pub(super) const MAX_PENDING_PER_CREDENTIAL: usize = 8;

struct Live {
    number: u64,
    signal: watch::Sender<Option<CloseReason>>,
    active: bool,
}

#[derive(Default)]
struct State {
    next_number: u64,
    live: HashMap<String, Vec<Live>>,
    /// Credential ids revoked in this process.
    revoked: HashSet<String>,
}

/// Shared by every clone of `Devices`.
#[derive(Default)]
pub(super) struct PeerConnectionRegistry {
    state: Mutex<State>,
}

impl PeerConnectionRegistry {
    /// Register a pending connection.
    pub(super) fn register(
        self: &Arc<Self>,
        credential_id: &str,
    ) -> Result<PeerConnectionGuard, RegisterRefusal> {
        let mut st = self.state.lock();
        if st.revoked.contains(credential_id) {
            return Err(RegisterRefusal::Revoked);
        }
        let pending = st
            .live
            .get(credential_id)
            .map_or(0, |l| l.iter().filter(|c| !c.active).count());
        if pending >= MAX_PENDING_PER_CREDENTIAL {
            return Err(RegisterRefusal::TooMany);
        }
        let number = st.next_number;
        st.next_number += 1;
        let (signal, rx) = watch::channel(None);
        st.live
            .entry(credential_id.to_string())
            .or_default()
            .push(Live {
                number,
                signal,
                active: false,
            });
        Ok(PeerConnectionGuard {
            registry: Arc::clone(self),
            credential_id: credential_id.to_string(),
            number,
            rx,
        })
    }

    /// Make a pending connection the active one, firing the previous one with
    /// `Replaced`. `false`, with nothing changed, when it was already fired.
    fn activate(&self, credential_id: &str, number: u64) -> bool {
        let mut st = self.state.lock();
        let Some(list) = st.live.get_mut(credential_id) else {
            return false;
        };
        let usable = list
            .iter()
            .any(|c| c.number == number && c.signal.borrow().is_none());
        if !usable {
            return false;
        }
        list.retain_mut(|c| {
            if c.number == number {
                c.active = true;
                true
            } else if c.active {
                // Its guard can still read the reason after the sender drops.
                fire(&c.signal, CloseReason::Replaced);
                false
            } else {
                true
            }
        });
        true
    }

    /// Set the revoked marker and fire every connection of the credential,
    /// pending ones too, in one critical section. Returns how many this call
    /// fired.
    pub(super) fn close(&self, credential_id: &str, reason: CloseReason) -> usize {
        let mut st = self.state.lock();
        st.revoked.insert(credential_id.to_string());
        st.live
            .get(credential_id)
            .into_iter()
            .flatten()
            .filter(|c| fire(&c.signal, reason))
            .count()
    }

    pub(super) fn is_connected(&self, credential_id: &str) -> bool {
        self.state
            .lock()
            .live
            .get(credential_id)
            .is_some_and(|l| l.iter().any(|c| c.active))
    }

    /// Remove this connection's own entry only.
    fn remove(&self, credential_id: &str, number: u64) {
        let mut st = self.state.lock();
        if let Some(list) = st.live.get_mut(credential_id) {
            list.retain(|c| c.number != number);
            if list.is_empty() {
                st.live.remove(credential_id);
            }
        }
    }
}

/// A registered connection of a peer credential. Dropping it removes it,
/// never another one.
pub struct PeerConnectionGuard {
    registry: Arc<PeerConnectionRegistry>,
    credential_id: String,
    number: u64,
    rx: watch::Receiver<Option<CloseReason>>,
}

impl PeerConnectionGuard {
    /// Call once the hello is accepted: this becomes the credential's active
    /// connection. `false` when it must close instead and may not be served.
    pub fn activate(&self) -> bool {
        self.registry.activate(&self.credential_id, self.number)
    }

    /// Resolves when the connection must close, at once if it already must.
    /// Cancel-safe. A replaced connection's sender is gone with its entry, but
    /// the reason it was fired with stays readable.
    pub async fn closed(&self) -> CloseReason {
        fired(&self.rx).await
    }

    /// Why the connection must close, if it does.
    pub fn reason(&self) -> Option<CloseReason> {
        *self.rx.borrow()
    }

    /// An owned "has this connection been told to close?", for the client
    /// router: it stays true after a replaced entry is gone.
    pub fn closing_check(&self) -> impl Fn() -> bool + Send + Sync + use<> {
        let rx = self.rx.clone();
        move || rx.borrow().is_some()
    }
}

impl Drop for PeerConnectionGuard {
    fn drop(&mut self) {
        self.registry.remove(&self.credential_id, self.number);
    }
}
