//! The peer pieces of one daemon: the directory, the mail router over both
//! ways to a peer, the room-list refresher, and the hooks that wake them.

use std::sync::{Arc, Weak};

use tokio::runtime::Handle;

use super::{LinkedTransport, MailRouter, Mailbox, PeerDirectory, SenderInbox, Timings};
use crate::agent_api::http::mail_context;
use crate::agent_api::state::AgentApiState;
use crate::agent_api::verbs::mail_lead_harness;
use crate::client_router::{ClientRouter, LiveHook};
use crate::db::Database;
use crate::devices::Devices;
use crate::peer_link::{PeerLinks, PeerRoute};
use crate::peer_rooms::refresh::{self, Refresher};

/// Builds the directory, the router and the refresher over `links` and
/// `clients`, and binds the live and unlinked hooks. Call it before `PeerLinks::start` and before
/// anything serves, so the hooks miss nothing.
pub(crate) fn wire(
    db: Arc<Database>,
    links: &Arc<PeerLinks>,
    clients: &Arc<ClientRouter>,
    devices: &Devices,
    runtime: Handle,
    api: Option<&Arc<AgentApiState>>,
) -> (PeerDirectory, Arc<MailRouter>, Arc<Refresher>) {
    let directory = PeerDirectory::new(Arc::clone(links), devices.clone());
    let transport = Arc::new(LinkedTransport::new(
        Arc::clone(links),
        Arc::clone(clients),
        directory.clone(),
    ));
    let inbox = Arc::new(RoomInbox {
        db: Arc::clone(&db),
        api: api.map(Arc::downgrade),
    });
    let timings = Timings::default();
    let refresher = Arc::new(Refresher::new(
        Arc::clone(&db),
        PeerRoute::new(Arc::clone(links), Arc::clone(clients)),
        directory.clone(),
        &runtime,
        refresh::Timings::default(),
    ));
    let router = Arc::new(MailRouter::new(db, transport, inbox, runtime, timings));
    links.set_live_hook(wake_hook(&router, &refresher));
    clients.set_live_hook(wake_hook(&router, &refresher));
    links.set_unlinked_hook(unlinked_hook(&router, &refresher));
    devices.set_unlinked_hook(unlinked_hook(&router, &refresher));
    // Nothing is live yet: a link's hook drains what an earlier run queued.
    router.start();
    refresher.start();
    (directory, router, refresher)
}

/// Holds both weakly: they hold the links and the client router that own the
/// hooks.
fn wake_hook(router: &Arc<MailRouter>, refresher: &Arc<Refresher>) -> LiveHook {
    let router = Arc::downgrade(router);
    let refresher = Arc::downgrade(refresher);
    Arc::new(move |daemon_id| {
        if let Some(router) = router.upgrade() {
            router.wake_live(daemon_id);
        }
        if let Some(refresher) = refresher.upgrade() {
            refresher.wake_live(daemon_id);
        }
    })
}

/// Weak like [`wake_hook`]: the directory both use holds both owners.
fn unlinked_hook(router: &Arc<MailRouter>, refresher: &Arc<Refresher>) -> LiveHook {
    let router = Arc::downgrade(router);
    let refresher = Arc::downgrade(refresher);
    Arc::new(move |daemon_id| {
        if let Some(router) = router.upgrade() {
            router.wake_unlinked(daemon_id);
        }
        if let Some(refresher) = refresher.upgrade() {
            refresher.wake_unlinked();
        }
    })
}

/// The senders' mailboxes, over the stored rooms.
struct RoomInbox {
    db: Arc<Database>,
    /// Weak: the state holds the router.
    api: Option<Weak<AgentApiState>>,
}

impl SenderInbox for RoomInbox {
    fn recipient(
        &self,
        from_room_id: &str,
        from_harness_id: Option<&str>,
    ) -> Result<Option<Mailbox>, String> {
        let rooms = self.db.all_rooms()?;
        let Some(room) = rooms.iter().find(|r| r.id == from_room_id) else {
            return Ok(None);
        };
        let lead = || match self.api.as_ref().and_then(Weak::upgrade) {
            Some(api) => {
                let mail = mail_context(&api);
                mail_lead_harness(room, mail.policy, mail.agent_sees_mcp)
            }
            // By kind only: there are no Settings to look at.
            None => room
                .harnesses
                .iter()
                .find(|h| matches!(h.kind.as_str(), "claude" | "opencode" | "hermes")),
        };
        let harness = from_harness_id
            .and_then(|id| room.harnesses.iter().find(|h| h.id == id))
            .or_else(lead);
        Ok(harness.map(|h| Mailbox {
            room_id: room.id.clone(),
            harness_id: h.id.clone(),
        }))
    }

    fn changed(&self, mailbox: &Mailbox) {
        if let Some(api) = self.api.as_ref().and_then(Weak::upgrade) {
            api.notify_mail_changed(&mailbox.room_id, &mailbox.harness_id);
        }
    }
}
