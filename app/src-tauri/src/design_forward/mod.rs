//! The design preview tunnel (#992): a loopback HTTP forwarder that lets the
//! design pane's iframe show a remote room's preview.
//!
//! The daemon's own preview server listens on the host's loopback, which is
//! useless from here. For a room on a remote daemon, `design_preview_base`
//! returns this forwarder's URL instead (`http://127.0.0.1:<port>/preview/
//! <token>/`); each file the iframe asks for is pulled from the remote
//! daemon with `design.fetch`, in pages. The forwarder binds `127.0.0.1`
//! only, checks `Host` against its own address (DNS rebinding), and takes the
//! daemon and room from the token, never from the request. The local daemon
//! keeps its own direct URL. See docs/skeind-p3-design.md, "Design preview
//! tunnel".

mod serve;
mod tokens;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use skein_proto::request::DesignRequest;
use skein_proto::{Reply, Request};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

use crate::daemon_conn::DaemonSet;
use serve::Backend;
use tokens::Tokens;

/// The managed state: the token map and the lazily started server.
#[derive(Default)]
pub(crate) struct DesignForward {
    tokens: Arc<Tokens>,
    /// The running server: its port and task. Replaced when the task ended.
    server: Mutex<Option<(u16, JoinHandle<()>)>>,
}

impl DesignForward {
    /// The base URL (ending in `/`) of the preview of `room_id` on the remote
    /// daemon `daemon_id`. Starts the server on the first call.
    ///
    /// # Errors
    /// The loopback listener could not be bound.
    pub(crate) async fn base_url<B: Backend>(
        &self,
        backend: B,
        daemon_id: &str,
        room_id: &str,
    ) -> Result<String, String> {
        let port = {
            // Held across the bind, so two callers never start two servers.
            let mut server = self.server.lock().await;
            match server.as_ref() {
                Some((port, task)) if !task.is_finished() => *port,
                // First call, or the server task ended: bind a new one (the
                // port may change, the token map stays).
                _ => {
                    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
                        .await
                        .map_err(|e| format!("the design preview tunnel could not start: {e}"))?;
                    let port = listener
                        .local_addr()
                        .map_err(|e| format!("the design preview tunnel could not start: {e}"))?
                        .port();
                    let task =
                        tokio::spawn(serve::serve(listener, Arc::clone(&self.tokens), backend));
                    *server = Some((port, task));
                    port
                }
            }
        };
        let token = self.tokens.mint(daemon_id, room_id);
        Ok(format!("http://127.0.0.1:{port}/preview/{token}/"))
    }

    /// Forgets the tokens of a removed host.
    pub(crate) fn forget_daemon(&self, daemon_id: &str) {
        self.tokens.forget_daemon(daemon_id);
    }
}

/// The real backend: the app's daemon set.
#[derive(Clone)]
pub(crate) struct SetBackend(pub(crate) DaemonSet);

impl Backend for SetBackend {
    fn is_remote(&self, daemon_id: &str) -> bool {
        self.0
            .resolve(Some(daemon_id))
            .is_ok_and(|supervisor| !supervisor.is_local())
    }

    async fn fetch(&self, daemon_id: &str, request: DesignRequest) -> Result<Vec<u8>, String> {
        let link = self.0.link(Some(daemon_id))?;
        match link.request(Request::Design(request), None).await? {
            Reply::Bytes(bytes) => Ok(bytes),
            Reply::Json(_) => Err("the daemon answered with json, expected bytes".to_owned()),
        }
    }
}
