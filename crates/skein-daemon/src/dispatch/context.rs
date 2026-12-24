//! What the dispatcher knows about who sent a request (#977).

/// Where a request came from. There is no default: every construction names
/// its origin, so a transport that forgets to set it does not compile instead
/// of being treated as local. A network transport (slice 3, #978) must call
/// `Dispatcher::dispatch_with` with `Remote`, never `dispatch` or
/// `dispatch_from`, which are for the local socket and in-process callers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionOrigin {
    /// The owner-only local socket: the user themself.
    Local,
    /// A paired device over the network.
    Remote { device_id: String },
    /// Another skeind (#1108). It may send the `peer` group only
    /// (`peer_scope`). `credential_id` is the peer credential that
    /// authenticated an accepted connection; `None` is a request over a link
    /// this daemon dialed, where there is no credential on this side.
    Peer {
        peer_daemon_id: String,
        credential_id: Option<String>,
    },
}

/// The per-request facts a command group may read. No `Default`: name the
/// origin through `local`, `remote` or `peer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestContext {
    /// The socket connection (`Table::client_id`); `None` = none (#983).
    pub client: Option<u64>,
    pub origin: ConnectionOrigin,
}

impl RequestContext {
    /// A local request from socket connection `client`.
    #[must_use]
    pub fn local(client: Option<u64>) -> Self {
        Self {
            client,
            origin: ConnectionOrigin::Local,
        }
    }

    /// A request from the paired device `device_id` over the network, on
    /// connection `client`.
    #[must_use]
    pub fn remote(client: Option<u64>, device_id: String) -> Self {
        Self {
            client,
            origin: ConnectionOrigin::Remote { device_id },
        }
    }

    /// A request from the daemon `peer_daemon_id` on connection `client`;
    /// `credential_id` as in [`ConnectionOrigin::Peer`].
    #[must_use]
    pub fn peer(
        client: Option<u64>,
        peer_daemon_id: String,
        credential_id: Option<String>,
    ) -> Self {
        Self {
            client,
            origin: ConnectionOrigin::Peer {
                peer_daemon_id,
                credential_id,
            },
        }
    }
}
