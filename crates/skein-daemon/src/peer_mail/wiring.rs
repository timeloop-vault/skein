//! The mail pieces of one daemon: the directory, the router over both ways to
//! a peer, and the hooks that wake it.

use std::sync::Arc;

use tokio::runtime::Handle;

use super::{LinkedTransport, MailRouter, PeerDirectory, Timings};
use crate::client_router::{ClientRouter, LiveHook};
use crate::db::Database;
use crate::devices::Devices;
use crate::peer_link::PeerLinks;

/// Builds the directory and the router over `links` and `clients`, and binds
/// both live hooks. Call it before `PeerLinks::start` and before anything
/// serves, so the hooks miss no connection.
pub(crate) fn wire(
    db: Arc<Database>,
    links: &Arc<PeerLinks>,
    clients: &Arc<ClientRouter>,
    devices: &Devices,
    runtime: Handle,
) -> (PeerDirectory, Arc<MailRouter>) {
    let directory = PeerDirectory::new(Arc::clone(links), devices.clone());
    let transport = Arc::new(LinkedTransport::new(Arc::clone(links), Arc::clone(clients)));
    let router = Arc::new(MailRouter::new(db, transport, runtime, Timings::default()));
    links.set_live_hook(wake_hook(&router));
    clients.set_live_hook(wake_hook(&router));
    // Nothing is live yet: a link's hook drains what an earlier run queued.
    router.start();
    (directory, router)
}

/// Holds the router weakly: the router holds the links and the client router
/// that own the hooks.
fn wake_hook(router: &Arc<MailRouter>) -> LiveHook {
    let router = Arc::downgrade(router);
    Arc::new(move |daemon_id| {
        if let Some(router) = router.upgrade() {
            router.wake_live(daemon_id);
        }
    })
}
