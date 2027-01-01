//! The live connections of each paired device (#979), so a revoke or a token
//! expiry can close them and `devices.list` can count them. One mutex over
//! the whole state; nothing here logs a token, a code or a hash of either.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parking_lot::Mutex;
use tokio::sync::watch;

use super::is_expired;

/// Why a connection must close.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    Revoked,
    Expired,
    /// A newer connection of the same peer credential took its place (#1108).
    /// Device connections never get it.
    Replaced,
}

/// Why a connection was not registered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegisterRefusal {
    /// The device was revoked in this process.
    Revoked,
    /// The device already has the most live connections it may have.
    TooMany,
}

struct Live {
    number: u64,
    signal: watch::Sender<Option<CloseReason>>,
    expires_ms: Option<i64>,
}

impl Live {
    /// Fire once; the first reason stays. Returns whether this call fired it.
    fn fire(&self, reason: CloseReason) -> bool {
        fire(&self.signal, reason)
    }
}

/// Fire a connection's close signal once; the first reason stays. Returns
/// whether this call fired it.
pub(super) fn fire(signal: &watch::Sender<Option<CloseReason>>, reason: CloseReason) -> bool {
    signal.send_if_modified(|v| {
        if v.is_some() {
            false
        } else {
            *v = Some(reason);
            true
        }
    })
}

/// Wait for a close signal. Cancel-safe.
pub(super) async fn fired(rx: &watch::Receiver<Option<CloseReason>>) -> CloseReason {
    let mut rx = rx.clone();
    // The watch `Ref` is copied out at once: held across the `pending`
    // await below it would make this future `!Send`.
    let waited = rx
        .wait_for(Option::is_some)
        .await
        .map(|v| v.expect("waited for Some"));
    match waited {
        Ok(reason) => reason,
        // The sender lives in the registry as long as the guard does.
        Err(_) => std::future::pending().await,
    }
}

#[derive(Default)]
struct State {
    next_number: u64,
    live: HashMap<String, Vec<Live>>,
    /// Device ids revoked in this process.
    revoked: HashSet<String>,
}

/// Shared by every clone of `Devices`.
#[derive(Default)]
pub(super) struct ConnectionRegistry {
    state: Mutex<State>,
}

impl ConnectionRegistry {
    pub(super) fn register(
        self: &Arc<Self>,
        device_id: &str,
        expires_ms: Option<i64>,
        max_per_device: usize,
    ) -> Result<ConnectionGuard, RegisterRefusal> {
        let mut st = self.state.lock();
        if st.revoked.contains(device_id) {
            return Err(RegisterRefusal::Revoked);
        }
        let count = st.live.get(device_id).map_or(0, Vec::len);
        if count >= max_per_device {
            return Err(RegisterRefusal::TooMany);
        }
        let number = st.next_number;
        st.next_number += 1;
        let (signal, rx) = watch::channel(None);
        st.live
            .entry(device_id.to_string())
            .or_default()
            .push(Live {
                number,
                signal,
                expires_ms,
            });
        Ok(ConnectionGuard {
            registry: Arc::clone(self),
            device_id: device_id.to_string(),
            number,
            rx,
        })
    }

    pub(super) fn count(&self, device_id: &str) -> usize {
        self.state.lock().live.get(device_id).map_or(0, Vec::len)
    }

    pub(super) fn device_count(&self) -> usize {
        let st = self.state.lock();
        st.live.values().filter(|c| !c.is_empty()).count()
    }

    pub(super) fn close_expired(&self, now_ms: i64) -> usize {
        let st = self.state.lock();
        st.live
            .values()
            .flatten()
            .filter(|c| is_expired(c.expires_ms, now_ms) && c.fire(CloseReason::Expired))
            .count()
    }

    /// Set the revoked marker and fire every live connection of the device,
    /// in one critical section.
    pub(super) fn revoke(&self, device_id: &str) {
        let mut st = self.state.lock();
        st.revoked.insert(device_id.to_string());
        for c in st.live.get(device_id).into_iter().flatten() {
            c.fire(CloseReason::Revoked);
        }
    }

    fn remove(&self, device_id: &str, number: u64) {
        let mut st = self.state.lock();
        if let Some(list) = st.live.get_mut(device_id) {
            list.retain(|c| c.number != number);
            if list.is_empty() {
                st.live.remove(device_id);
            }
        }
    }
}

/// One registered connection. Dropping it removes the connection.
pub struct ConnectionGuard {
    registry: Arc<ConnectionRegistry>,
    device_id: String,
    number: u64,
    rx: watch::Receiver<Option<CloseReason>>,
}

impl ConnectionGuard {
    /// Resolves when the connection must close, at once if it already must.
    /// Cancel-safe.
    pub async fn closed(&self) -> CloseReason {
        fired(&self.rx).await
    }

    /// Why the connection must close, if it does.
    pub fn reason(&self) -> Option<CloseReason> {
        *self.rx.borrow()
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        self.registry.remove(&self.device_id, self.number);
    }
}
